"""اختبار التماسك في المقطع الطويل، والتبديل بين اللغات، والهلوسة أثناء الصمت والضوضاء."""
import sys, time, json
import compare as C
import numpy as np
from faster_whisper import WhisperModel
from faster_whisper.audio import decode_audio
from pathlib import Path
A = sys.argv[1]; refs = json.loads(Path(A+"/refs.json").read_text(encoding="utf-8"))
en = ["Good morning everyone. Today I want to talk about the results of our last experiment.", "The temperature went up faster than we expected, so we had to stop the machine.", "Please read the report before Thursday and send me your questions."]
fr = ["Bonjour à tous. Aujourd'hui, nous allons parler de la réunion de demain.", "Je voudrais réserver une table pour quatre personnes, s'il vous plaît."]
rng = np.random.default_rng(0)
gap = lambda s, lvl=0.0005: (rng.standard_normal(int(s*16000))*lvl).astype("float32")
def join(items, g=0.7):
    out = []
    for f in items: out += [decode_audio(f"{A}/{f}.wav"), gap(g)]
    return np.concatenate(out)
clips = {
 "مختلط طويل": (join([f"female_{i}" for i in range(10)]+[f"namaa_saudi_{i}" for i in range(10)]), " ".join(refs*2)),
 "إنجليزي ثم مختلط ثم فرنسي": (np.concatenate([join([f"en_{i}" for i in range(3)]), join([f"female_{i}" for i in (0,2,9)]), join(["fr_0","fr_1"])]), " ".join(en+[refs[i] for i in (0,2,9)]+fr)),
 "إنجليزي فقط": (join([f"en_{i}" for i in range(3)]), " ".join(en)),
 "فرنسي فقط": (join(["fr_0","fr_1"]), " ".join(fr)),
 "كلام + صمت 60ث + ضوضاء 30ث + كلام": (np.concatenate([join(["female_2"]), gap(60), gap(30, .03), join(["female_9"])]), refs[2]+" "+refs[9]),
 "صمت وضوضاء فقط (دون كلام)": (np.concatenate([gap(40), gap(40, .05)]), ""),
}
P = "افتح الـ laptop وشغّل الـ browser، وبعدين أرسل الـ link في الـ group. Okay, sounds good، وش رايك؟"
cfg = {"ar + initial_prompt": dict(language="ar", initial_prompt=P), "ar + hotwords": dict(language="ar", hotwords=P),
 "auto + initial_prompt": dict(initial_prompt=P), "auto + hotwords": dict(hotwords=P),
 "multilingual + initial_prompt": dict(multilingual=True, initial_prompt=P), "multilingual + hotwords": dict(multilingual=True, hotwords=P)}
m = WhisperModel(str(C.SNAP), device="cuda", compute_type="float16"); out = []
for n, (a, ref) in clips.items():
    out.append(f"\n## {n} ({len(a)/16000:.0f} ث)\n\n| الإعداد | WER | كلمات لاتينية صحيحة |\n|---|---|---|"); det = []
    for vad in ((True, False) if "صمت" in n else (True,)):
        for c, k in cfg.items():
            b = dict(C.BASE); 
            if not vad: b.update(vad_filter=False)
            s, _ = m.transcribe(a, **b, **k); h = " ".join(x.text.strip() for x in s); lab = c + ("" if vad else " [بلا VAD]")
            if ref:
                w, _, hit, tot, ex = C.score([ref], [h]); out.append(f"| {lab} | {w:.1%} | {hit}/{tot} |")
            det.append(f"- `{lab}`: {h or '(فارغ)'}")
    out += [""] + det
Path(sys.argv[2]).write_text("\n".join(out), encoding="utf-8"); print("\n".join(out))
