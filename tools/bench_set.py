"""يقيس محركًا على مجموعة مقاطع قصيرة. python tools/bench_set.py <engine> <model> <مجلد فيه refs.json و*.wav> [--gpu] [--fast]"""
import json, subprocess, sys, time
from pathlib import Path
import compare
sys.stdout.reconfigure(encoding="utf-8")
a = [x for x in sys.argv[1:] if not x.startswith("--")]; d = Path(a[2]); refs = json.loads((d / "refs.json").read_text(encoding="utf-8"))
p = subprocess.Popen([str(Path(a[0]).resolve())], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
send = lambda **o: (p.stdin.write(json.dumps(o, ensure_ascii=False) + "\n"), p.stdin.flush())
def until(*k):
    ev = []
    for l in p.stdout:
        ev.append(json.loads(l))
        if ev[-1]["ev"] in k: return ev
    sys.exit("انتهى المحرك")
send(cmd="load", model=a[1], vad=str(Path(__file__).resolve().parents[1] / "engine/assets/silero-vad.ggml"), gpu="--gpu" in sys.argv, fast="--fast" in sys.argv); until("ready", "fatal")
R, H, took = [], [], 0
for voice in ("namaa_saudi", "female"):
    for i, r in enumerate(refs[:10]):
        send(cmd="job", id=1, path=str((d / f"{voice}_{i}.wav").resolve()), lang="mixed"); ev = until("done", "error", "failed")
        R.append(r); H.append(" ".join(e["text"] for e in ev if e["ev"] == "segment" and e["text"])); took += ev[-1].get("took", 0)
w, c, h, n, x = compare.score(R, H); print(f"WER {w:.1%} CER {c:.1%} لاتيني {h}/{n} زائد {x} زمن {took:.1f}ث")
if "--show" in sys.argv: print("\n".join(H))
