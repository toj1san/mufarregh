"""يحوّل نموذج faster-whisper الموجود على الجهاز إلى صيغة whisper.cpp (q8_0) دون تحميل جديد.
يقرأ المصدر فقط ولا يعدّله.   python tools/convert_ct2.py <snapshot-dir> <out.bin>
"""
import json, re, struct, sys
from pathlib import Path
import numpy as np
from faster_whisper.feature_extractor import FeatureExtractor
sys.stdout.reconfigure(encoding="utf-8")
src, out = Path(sys.argv[1]), Path(sys.argv[2])
T = {0: np.float32, 1: np.int8, 2: np.int16, 3: np.int32, 4: np.float16}

mm = np.memmap(src / "model.bin", dtype=np.uint8, mode="r"); pos = 0
def rd(c):
    global pos
    n = struct.calcsize("<" + c); v = struct.unpack("<" + c, mm[pos:pos + n].tobytes())[0]; pos += n; return v
def rs():
    global pos
    n = rd("H"); v = mm[pos:pos + n].tobytes().rstrip(b"\0").decode(); pos += n; return v
ver, spec, rev = rd("I"), rs(), rd("I")
V = {}
for _ in range(rd("I")):
    name = rs(); dims = [rd("I") for _ in range(rd("B"))]; dt = T[rd("B")]; nb = rd("I")
    V[name] = np.frombuffer(mm, dtype=dt, count=nb // np.dtype(dt).itemsize, offset=pos).reshape(dims); pos += nb
print("spec", spec, ver, rev, "tensors", len(V))
if not any(n.endswith("weight_scale") for n in V): pass
else: sys.exit("النموذج مضغوط int8؛ هذا المحوّل يدعم float16/float32 فقط")
alias = {}
if pos < len(mm):
    for _ in range(rd("I")): a, b = rs(), rs(); alias[a] = b

used, W = set(), {}
def g(n):
    n = alias.get(n, n); used.add(n); return V[n]
def lin(dst, s, bias=True):
    W[dst + ".weight"] = g(s + "/weight")
    if bias: W[dst + ".bias"] = g(s + "/bias")
def norm(dst, s): W[dst + ".weight"], W[dst + ".bias"] = g(s + "/gamma"), g(s + "/beta")
def attn(dst, s, cross):
    if cross:
        parts = [(("query",), "linear_0"), (("key", "value"), "linear_1")]; last = "linear_2"
    else:
        parts = [(("query", "key", "value"), "linear_0")]; last = "linear_1"
    for names, l in parts:
        ws, bs = np.split(g(f"{s}/{l}/weight"), len(names)), np.split(g(f"{s}/{l}/bias"), len(names))
        for n, w, b in zip(names, ws, bs):
            W[f"{dst}.{n}.weight"] = w
            if n == "key": assert np.abs(b).max() == 0, "انحياز key يجب أن يكون صفرًا"
            else: W[f"{dst}.{n}.bias"] = b
    lin(f"{dst}.out", f"{s}/{last}")

for i in (1, 2): lin(f"encoder.conv{i}", f"encoder/conv{i}")
W["encoder.positional_embedding"] = g("encoder/position_encodings/encodings")
W["decoder.positional_embedding"] = g("decoder/position_encodings/encodings")
W["decoder.token_embedding.weight"] = g("decoder/embeddings/weight")
norm("encoder.ln_post", "encoder/layer_norm"); norm("decoder.ln", "decoder/layer_norm")
count = lambda k: 1 + max(int(m[1]) for n in V if (m := re.match(k + r"/layer_(\d+)/", n)))
NE, ND = count("encoder"), count("decoder")
for side, n in (("encoder", NE), ("decoder", ND)):
    for i in range(n):
        d, s = f"{side}.blocks.{i}", f"{side}/layer_{i}"
        norm(d + ".attn_ln", s + "/self_attention/layer_norm"); attn(d + ".attn", s + "/self_attention", False)
        if side == "decoder":
            norm(d + ".cross_attn_ln", s + "/attention/layer_norm"); attn(d + ".cross_attn", s + "/attention", True)
        norm(d + ".mlp_ln", s + "/ffn/layer_norm"); lin(d + ".mlp.0", s + "/ffn/linear_0"); lin(d + ".mlp.2", s + "/ffn/linear_1")
left = [n for n in V if n not in used and V[n].ndim > 0 and n not in alias and "projection" not in n and "alignment" not in n]
print("لم تُستخدم:", left); assert not left

nv, st = W["decoder.token_embedding.weight"].shape
nm = W["encoder.conv1.weight"].shape[1]
heads = st // 64
filt = FeatureExtractor(feature_size=nm).mel_filters.astype(np.float32); assert filt.shape == (nm, 201)

tok = json.loads((src / "tokenizer.json").read_text(encoding="utf-8"))["model"]["vocab"]
bs = list(range(33, 127)) + list(range(161, 173)) + list(range(174, 256)); cs = bs[:]; k = 0
for b in range(256):
    if b not in bs: bs.append(b); cs.append(256 + k); k += 1
u2b = {chr(c): b for b, c in zip(bs, cs)}
byid = {i: t for t, i in tok.items()}
words = [bytes(u2b[c] for c in byid.get(i, "")) for i in range(50257)]

def q8(a):
    x = a.astype(np.float32).reshape(-1, 32); d = np.abs(x).max(1) / 127.0
    inv = np.where(d > 0, 1 / np.where(d > 0, d, 1), 0)
    q = np.rint(x * inv[:, None]).astype(np.int8)
    r = np.empty(len(x), dtype=[("d", "<f2"), ("q", "i1", 32)]); r["d"], r["q"] = d, q; return r.tobytes()
F32 = {"encoder.conv1.bias", "encoder.conv2.bias", "encoder.positional_embedding", "decoder.positional_embedding"}
tmp = out.with_suffix(".part"); out.parent.mkdir(parents=True, exist_ok=True)
with open(tmp, "wb") as f:
    f.write(struct.pack("<12i", 0x67676D6C, nv, 1500, st, heads, NE, 448, st, heads, ND, nm, 2007))
    f.write(struct.pack("<2i", nm, 201)); f.write(filt.tobytes())
    f.write(struct.pack("<i", len(words)))
    for w in words: f.write(struct.pack("<i", len(w))); f.write(w)
    for name, a in W.items():
        a = np.asarray(a)
        if name in ("encoder.conv1.bias", "encoder.conv2.bias"): a = a.reshape(-1, 1)
        if name in F32 or a.ndim < 2: t, data = 0, a.astype("<f4").tobytes()
        elif a.ndim == 2: t, data = 8, q8(a)
        else: t, data = 1, a.astype("<f2").tobytes()
        n = name.encode(); f.write(struct.pack("<3i", a.ndim, len(n), t))
        for d in reversed(a.shape): f.write(struct.pack("<i", d))
        f.write(n); f.write(data)
tmp.replace(out); print("تم", out, round(out.stat().st_size / 1e9, 2), "GB")
