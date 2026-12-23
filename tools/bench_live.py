"""يقيس الكتابة أثناء التسجيل: ملف صوت يُقرأ بسرعته الطبيعية كأنه ميكروفون.
python tools/bench_live.py <engine> <model> <audio> <seconds> [ref.txt] [--gpu] [--fast] [--show] [--cores=0,1]
--cores يحصر المحرك في أنوية محددة لمحاكاة جهاز ضعيف"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path
import compare
sys.stdout.reconfigure(encoding="utf-8")
a = [x for x in sys.argv[1:] if not x.startswith("--")]
env = {**os.environ, "MUFARREGH_MIC_FILE": str(Path(a[2]).resolve())}
p = subprocess.Popen([str(Path(a[0]).resolve())], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8", env=env)
cores = next(([int(c) for c in x[8:].split(",")] for x in sys.argv if x.startswith("--cores=")), None)
if cores: import ctypes; k = ctypes.windll.kernel32; k.SetProcessAffinityMask.argtypes = [ctypes.c_void_p, ctypes.c_size_t]; assert k.SetProcessAffinityMask(int(p._handle), sum(3 << 2 * c for c in cores))
send = lambda **o: (p.stdin.write(json.dumps(o, ensure_ascii=False) + "\n"), p.stdin.flush())
send(cmd="load", model=a[1], vad=str(Path(__file__).resolve().parents[1] / "engine/assets/silero-vad.ggml"), gpu="--gpu" in sys.argv, fast="--fast" in sys.argv, threads=len(cores or []))
wav = Path(tempfile.mkdtemp()) / "live.wav"; t0 = off = None; part, fin, text, first = [], [], [], None
for l in p.stdout:
    e = json.loads(l); now = time.time()
    if e["ev"] == "ready": send(cmd="live", id=1, path=str(wav), lang="mixed")
    elif e["ev"] == "mic": t0 = now
    elif e["ev"] == "level" and not off and now - t0 >= float(a[3]): send(cmd="stop"); off = now
    elif e["ev"] in ("partial", "segment") and e["text"]:
        lag = now - t0 - e["end"]; first = first or (now - t0, e["text"])
        (part if e["ev"] == "partial" else fin).append(lag)
        if e["ev"] == "segment": text.append(e["text"])
        if "--show" in sys.argv: print(f'{now - t0:6.1f} {lag:5.2f} {"" if e["ev"] == "partial" else "■"} {e["text"]}')
    elif e["ev"] in ("done", "error", "failed", "fatal"): break
q = lambda v, k: sorted(v)[int((len(v) - 1) * k)] if v else float("nan")
print(e["ev"], e.get("msg", ""), f"أول كتابة {first[0]:.1f}ث | مؤقت: {len(part)} مرة، تأخر وسيط {q(part, .5):.2f}ث و90% {q(part, .9):.2f}ث | تثبيت: {len(fin)}، وسيط {q(fin, .5):.2f}ث و90% {q(fin, .9):.2f}ث | بعد الإيقاف {time.time() - off if off else 0:.1f}ث | WAV {wav.stat().st_size}")
if len(a) > 4:
    w, c, h, n, x = compare.score([Path(a[4]).read_text(encoding="utf-8")], [" ".join(text)]); print(f"WER {w:.1%} CER {c:.1%} لاتيني {h}/{n} زائد {x}")
p.stdin.close()
