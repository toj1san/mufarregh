"""مقارنة إعدادات faster-whisper على مقاطع مختلطة معروفة النص.
python tools/compare.py <refs.json> <out.md> <label=glob-pattern-with-{i}> ...
"""
import sys, json, re, os, time, collections
from pathlib import Path
sys.stdout.reconfigure(encoding="utf-8")
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import sysconfig
sp = Path(sysconfig.get_paths()["purelib"])
for p in sp.glob("nvidia/*/bin"):
    os.add_dll_directory(str(p)); os.environ["PATH"] = f"{p};" + os.environ["PATH"]
import jiwer
from faster_whisper import WhisperModel
from faster_whisper.audio import decode_audio

SNAP = next((Path.home()/".arabic-studio/models/hf/hub/models--Systran--faster-whisper-large-v3/snapshots").iterdir())
PROMPT = "افتح الـ laptop وشغّل الـ browser، وبعدين أرسل الـ link في الـ group. Okay, let's start، وش رايك؟"
VAD = dict(vad_filter=True, vad_parameters=dict(threshold=0.35, min_silence_duration_ms=1000, speech_pad_ms=400))
BASE = dict(task="transcribe", beam_size=5, condition_on_previous_text=False, **VAD)
CFG = {}
for name, lang in {"ar": dict(language="ar"), "auto": {}, "multilingual": dict(multilingual=True), "ar+multilingual": dict(language="ar", multilingual=True)}.items():
    CFG[name] = lang
    CFG[name+" + initial_prompt"] = dict(lang, initial_prompt=PROMPT)
    CFG[name+" + hotwords"] = dict(lang, hotwords=PROMPT)

def norm(t):
    t = re.sub(r"[\u064b-\u0652\u0640]", "", t.lower())
    t = re.sub("[أإآ]", "ا", t).replace("ى", "ي").replace("ة", "ه")
    t = re.sub(r"[^\w\s]", " ", t)
    t = re.sub(r"([\u0600-\u06ff])(?=[a-z])", r"\1 ", t)
    return " ".join(t.split())
lat = lambda s: re.findall(r"[a-z]+", s)

def score(refs, hyps):
    r = [norm(x) for x in refs]; h = [norm(x) or "-" for x in hyps]
    tot = hit = extra = 0
    for a, b in zip(r, h):
        A, B = collections.Counter(lat(a)), collections.Counter(lat(b))
        tot += sum(A.values()); hit += sum((A & B).values()); extra += sum((B - A).values())
    return jiwer.wer(r, h), jiwer.cer(r, h), hit, tot, extra

if __name__ == "__main__":
    refs = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    m = WhisperModel(str(SNAP), device="cuda", compute_type="float16")
    out = []
    for spec in sys.argv[3:]:
        label, pat = spec.split("=", 1)
        aud = [decode_audio(pat.replace("{i}", str(i))) for i in range(len(refs))]
        out += [f"\n## {label}\n", "| الإعداد | WER | CER | كلمات إنجليزية صحيحة بحروفها | لاتينية زائدة | ثوانٍ |", "|---|---|---|---|---|---|"]
        det = {}
        for n, c in CFG.items():
            t = time.time(); hy = []
            for a in aud:
                s, info = m.transcribe(a, **BASE, **c); hy.append(" ".join(x.text.strip() for x in s))
            w, ce, hit, tot, ex = score(refs, hy); det[n] = hy
            out.append(f"| {n} | {w:.1%} | {ce:.1%} | {hit}/{tot} | {ex} | {time.time()-t:.1f} |")
        out.append("\n### النصوص\n")
        for i, r in enumerate(refs):
            out.append(f"\n**{i}. المرجع:** {r}\n")
            for n in det: out.append(f"- `{n}`: {det[n][i]}")
    Path(sys.argv[2]).write_text("\n".join(out), encoding="utf-8")
    print("\n".join(l for l in out if l.startswith(("|", "\n##")) ))
