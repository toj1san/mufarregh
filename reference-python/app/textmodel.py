"""نموذج النص: مقاطع زمنية -> فقرات، وربط النص المعدَّل بتوقيته الأصلي."""
from __future__ import annotations

import re
from dataclasses import dataclass
from difflib import SequenceMatcher

RTL = re.compile(r"[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]")
STAMP = re.compile(r"^\[(?:\d+:)?\d{1,2}:\d{2}\]\s*")


@dataclass
class Segment:
    start: float
    end: float
    text: str


def is_rtl(text: str) -> bool:
    """فقرة فيها حضور عربي معتبر تُعرض من اليمين حتى لو بدأت بكلمة إنجليزية."""
    words = [w for w in text.split() if any(c.isalpha() for c in w)]
    if not words:
        return True
    return sum(bool(RTL.search(w)) for w in words) / len(words) >= 0.25


def clock(sec: float) -> str:
    s = int(sec)
    h, m, s = s // 3600, s % 3600 // 60, s % 60
    return f"{h}:{m:02d}:{s:02d}" if h else f"{m:02d}:{s:02d}"


def _is_break(prev: Segment, cur: Segment, words: int) -> bool:
    gap = cur.start - prev.end
    ended = prev.text.rstrip().endswith((".", "!", "؟", "?", "…"))
    return gap >= 2.0 or (words >= 45 and (ended or gap >= 0.6)) or words >= 90


def paragraphs(segs: list[Segment]) -> list[tuple[float, str]]:
    out: list[tuple[float, str]] = []
    buf: list[str] = []
    start, words, prev = 0.0, 0, None
    for s in segs:
        if prev and buf and _is_break(prev, s, words):
            out.append((start, " ".join(buf)))
            buf, words = [], 0
        if not buf:
            start = s.start
        buf.append(s.text.strip())
        words += len(s.text.split())
        prev = s
    if buf:
        out.append((start, " ".join(buf)))
    return out


def split_blocks(text: str) -> list[str]:
    """أسطر المحرر بلا ختم التوقيت."""
    blocks = (STAMP.sub("", line.strip()) for line in text.splitlines())
    return [b for b in blocks if b]


def _owners(segs: list[Segment], tokens: list[str]) -> list[int]:
    """لكل كلمة في النص المعدّل: رقم المقطع الزمني الذي تنتمي إليه."""
    src, own = [], []
    for i, s in enumerate(segs):
        for w in s.text.split():
            src.append(w)
            own.append(i)
    if not src:
        return [0] * len(tokens)
    if src == tokens:
        return own
    res = [0] * len(tokens)
    for op, a0, a1, b0, b1 in SequenceMatcher(None, src, tokens, autojunk=False).get_opcodes():
        for k in range(b0, b1):
            if op == "equal":
                res[k] = own[a0 + k - b0]
            elif op == "replace":
                res[k] = own[min(a0 + (k - b0) * (a1 - a0) // (b1 - b0), a1 - 1)]
            else:
                res[k] = own[max(a0 - 1, 0)]
    return res


def retime_paragraphs(segs: list[Segment], text: str) -> list[tuple[float, str]]:
    blocks = split_blocks(text)
    own = _owners(segs, [w for b in blocks for w in b.split()]) if segs else []
    out, k = [], 0
    for b in blocks:
        out.append((segs[own[k]].start if own else 0.0, b))
        k += len(b.split())
    return out


def retime_segments(segs: list[Segment], text: str) -> list[Segment]:
    tokens = [w for b in split_blocks(text) for w in b.split()]
    groups: dict[int, list[str]] = {}
    for w, i in zip(tokens, _owners(segs, tokens)):
        groups.setdefault(i, []).append(w)
    return [Segment(segs[i].start, segs[i].end, " ".join(ws)) for i, ws in sorted(groups.items())]


def render_blocks(paras: list[tuple[float, str]], stamps: bool) -> list[str]:
    return [f"[{clock(s)}] {t}" if stamps else t for s, t in paras]
