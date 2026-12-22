"""كتابة النتائج: Word وtxt وsrt، دون استبدال أي ملف إلا بإذن صريح."""
from __future__ import annotations

import os
import re
import tempfile
from pathlib import Path

from .textmodel import RTL, Segment, clock, is_rtl

FONT = "Arial"


def free_path(p: Path) -> Path:
    n, c = 2, p
    while c.exists():
        c = p.with_name(f"{p.stem} ({n}){p.suffix}")
        n += 1
    return c


def _atomic(path: Path, write, overwrite: bool) -> Path:
    """يكتب ملفًا مؤقتًا في المجلد نفسه ثم ينقله، فلا يبقى ملف ناقص إذا فشلت الكتابة."""
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".~", suffix=path.suffix, dir=path.parent)
    os.close(fd)
    try:
        write(tmp)
        if overwrite:
            os.replace(tmp, path)
            return path
        while True:
            path = free_path(path)
            try:
                os.rename(tmp, path)  # على ويندوز يفشل إن وُجد الهدف، فلا استبدال بالخطأ
                return path
            except FileExistsError:
                continue
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


# ---------------------------------------------------------------- Word
def _runs(text: str) -> list[tuple[str, bool]]:
    """تقسيم الفقرة إلى مقاطع اتجاهية: كل كلمة لاتينية/رقم داخل العربي مقطع LTR مستقل."""
    out: list[tuple[str, bool]] = []
    ch = r"A-Za-z0-9\u00c0-\u024f\u0370-\u052f"
    pat = rf"[{ch}](?:[{ch}'’_@#&+/\\.:\-]|(?<=\d),(?=\d))*%?"
    ltr = re.compile(rf"{pat}(?:[ ]+{pat})*")
    pos = 0
    for m in ltr.finditer(text):
        end = m.end()
        closed = end < len(text) and text[end] in ")]"  # "(approx.)" تبقى نقطتها داخل القوس
        while not closed and end > m.start() and text[end - 1] in ".:-/\\'’":  # ترقيم نهاية الجملة يتبع الفقرة
            end -= 1
        if m.start() > pos:
            out.append((text[pos:m.start()], True))
        out.append((text[m.start():end], False))
        pos = end
    if pos < len(text):
        out.append((text[pos:], True))
    return out


def _clean(t: str) -> str:
    return re.sub(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]", "", t)


def write_docx(path: str, title: str, duration: float, paras: list[tuple[float, str]], stamps: bool) -> None:
    from docx import Document
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn
    from docx.shared import Cm, Pt, RGBColor

    doc = Document()
    sec = doc.sections[0]
    sec.page_width, sec.page_height = Cm(21), Cm(29.7)
    sec.left_margin = sec.right_margin = Cm(2.3)
    sec.top_margin = sec.bottom_margin = Cm(2.2)
    if any(is_rtl(t) for _, t in paras) or not paras:
        sec._sectPr.append(OxmlElement("w:bidi"))

    for name, size in (("Normal", 13), ("Title", 20)):
        st = doc.styles[name]
        st.font.name, st.font.size = FONT, Pt(size)
        rpr = st.element.get_or_add_rPr()
        fonts = rpr.get_or_add_rFonts()
        for a in list(fonts.attrib):
            if "Theme" in a or "theme" in a:
                del fonts.attrib[a]
        for a in ("w:ascii", "w:hAnsi", "w:cs", "w:eastAsia"):
            fonts.set(qn(a), FONT)
        cs = rpr.find(qn("w:szCs"))
        if cs is None:
            cs = OxmlElement("w:szCs")
            rpr.find(qn("w:sz")).addnext(cs)
        cs.set(qn("w:val"), str(size * 2))
    normal = doc.styles["Normal"].paragraph_format
    normal.space_after, normal.line_spacing = Pt(10), 1.4
    if (line := doc.styles["Title"].element.pPr.find(qn("w:pBdr"))) is not None:
        line.getparent().remove(line)
    doc.styles["Title"].font.color.rgb = RGBColor(0x14, 0x3C, 0x3A)

    def add(text, style=None, color=None, size=None, stamp=None):
        rtl = is_rtl(text)
        p = doc.add_paragraph(style=style)
        ppr = p._p.get_or_add_pPr()
        # في فقرات bidi تُفهم start/left على أنها جهة بداية القراءة، أي اليمين
        p.alignment = WD_ALIGN_PARAGRAPH.LEFT
        bidi = OxmlElement("w:bidi")
        if not rtl:
            bidi.set(qn("w:val"), "0")
        ppr.insert_element_before(bidi, "w:adjustRightInd", "w:snapToGrid", "w:spacing", "w:ind",
                                  "w:contextualSpacing", "w:mirrorIndents", "w:jc", "w:outlineLvl", "w:rPr")

        def run(t, r_rtl, c=None, sz=None):
            r = p.add_run(t)
            if c:
                r.font.color.rgb = RGBColor(*c)
            if sz:
                r.font.size = Pt(sz)
                cs = OxmlElement("w:szCs")
                cs.set(qn("w:val"), str(int(sz * 2)))
                r._r.get_or_add_rPr().find(qn("w:sz")).addnext(cs)
            r.font.rtl = r_rtl
            return r

        if stamp:
            run(stamp, False, (0x6B, 0x75, 0x74), 10)
            run("  ", rtl)
        for t, r_rtl in (_runs(text) if rtl else [(text, False)]):
            run(t, r_rtl, color, size)
        return p

    doc.core_properties.title = _clean(title)
    doc.core_properties.author = ""
    add(_clean(title), style="Title")
    add(f"مدة المقطع: {clock(duration)}", color=(0x5B, 0x66, 0x65), size=11)
    for start, text in paras:
        text = _clean(text)
        if text:
            add(text, stamp=f"[{clock(start)}]" if stamps else None)
    if not paras:
        add("لم يُعثر على كلام في هذا المقطع.")
    doc.save(path)


# ---------------------------------------------------------------- نص وترجمة
def render_text(paras: list[tuple[float, str]], stamps: bool) -> str:
    return "\n\n".join(f"[{clock(s)}] {t}" if stamps else t for s, t in paras)


def _ts(x: float) -> str:
    ms = max(0, round(x * 1000))
    return f"{ms // 3600000:02d}:{ms // 60000 % 60:02d}:{ms // 1000 % 60:02d},{ms % 1000:03d}"


def render_srt(segs: list[Segment]) -> str:
    out = []
    for i, s in enumerate(segs, 1):
        t = s.text
        if RTL.search(t) and is_rtl(t):
            t = "\u202b" + t + "\u202c"  # يثبت اتجاه السطر في المشغلات
        out.append(f"{i}\n{_ts(s.start)} --> {_ts(max(s.end, s.start + 0.2))}\n{t}\n")
    return "\n".join(out)


def targets(source: Path, folder: Path | None, formats: list[str]) -> dict[str, Path]:
    base = folder or source.parent
    return {f: base / f"{source.stem}.{f}" for f in formats}


def save(target: Path, fmt: str, *, title: str, duration: float, paras, segs, stamps: bool, overwrite: bool) -> Path:
    if fmt == "docx":
        fn = lambda tmp: write_docx(tmp, title, duration, paras, stamps)
    else:
        body = render_srt(segs) if fmt == "srt" else render_text(paras, stamps) + "\n"
        # utf-8-sig: يفتح العربية صحيحة في كل برامج ويندوز
        fn = lambda tmp: Path(tmp).write_text(body, encoding="utf-8-sig", newline="\r\n")
    return _atomic(target, fn, overwrite)
