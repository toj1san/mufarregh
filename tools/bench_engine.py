"""يشغّل محرك Rust على ملفات ويقيس الدقة والسرعة.
python tools/bench_engine.py <engine.exe> <model.bin> <out.json> [--gpu] [--fast] ملف[=مرجع.txt] ...
"""
import json, os, subprocess, sys, time
from pathlib import Path
sys.stdout.reconfigure(encoding="utf-8")
a = [x for x in sys.argv[1:] if not x.startswith("--")]
eng, model, out, files = str(Path(a[0]).resolve()), a[1], a[2], a[3:]
p = subprocess.Popen([eng], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(out + ".log", "w"), text=True, encoding="utf-8")
def send(o): p.stdin.write(json.dumps(o, ensure_ascii=False) + "\n"); p.stdin.flush()
def until(*k):
    ev = []
    for l in p.stdout:
        e = json.loads(l); ev.append(e)
        if e["ev"] in k: return ev
    sys.exit(f"انتهى المحرك: {p.wait()}")
t = time.time()
send(dict(cmd="load", model=str(Path(model).resolve()), vad=str(Path(__file__).resolve().parents[1] / "engine/assets/silero-vad.ggml"), gpu="--gpu" in sys.argv, fast="--fast" in sys.argv, threads=int(os.environ.get("MF_THREADS", 0))))
print("load", until("ready", "fatal")[-1], round(time.time() - t, 1), flush=True); res = {}
for i, f in enumerate(files):
    f, _, ref = f.partition("=")
    send(dict(cmd="job", id=i, path=str(Path(f).resolve()), lang="mixed")); ev = until("done", "error", "failed")
    text = " ".join(e["text"] for e in ev if e["ev"] == "segment" and e["text"]); d = next((e["duration"] for e in ev if e["ev"] == "started"), 0)
    last = ev[-1]; line = f"{Path(f).name}: {last['ev']} {last.get('msg','')} مدة {d:.0f}ث زمن {last.get('took',0):.1f}ث"
    if ref:
        import compare; w, c, h, n, x = compare.score([Path(ref).read_text(encoding="utf-8")], [text]); line += f" WER {w:.1%} لاتيني {h}/{n}"
    print(line, flush=True); res[f] = dict(text=text, events=ev)
Path(out).write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding="utf-8")
