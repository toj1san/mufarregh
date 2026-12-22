"""واجهة مفرّغ: عربية من اليمين لليسار."""
from __future__ import annotations

import ctypes
import json
import os
import subprocess
import sys
import threading
import traceback
from dataclasses import dataclass, field
from pathlib import Path

from PySide6.QtCore import QEvent, QObject, QSize, Qt, QTimer, Signal
from PySide6.QtGui import QFont, QFontDatabase, QFontMetrics, QIcon, QKeySequence, QShortcut, QTextBlockFormat, QTextCursor
from PySide6.QtWidgets import (QApplication, QCheckBox, QComboBox, QDialog, QFileDialog, QFrame, QHBoxLayout, QLabel,
                               QLineEdit, QListWidget, QListWidgetItem, QMainWindow, QMessageBox, QProgressBar,
                               QPushButton, QSplitter, QStackedWidget, QTextEdit, QVBoxLayout, QWidget)

from . import engine, exporters
from .controller import Controller
from .textmodel import Segment, clock, is_rtl, paragraphs, render_blocks, retime_paragraphs, retime_segments

APP = "مفرّغ"
EXTS = {".mp3", ".wav", ".m4a", ".ogg", ".opus", ".flac", ".aac", ".mp4", ".mkv", ".mov", ".webm",
        ".m4v", ".avi", ".wma", ".wmv", ".3gp", ".amr", ".oga"}
LANGS = [("مختلط / تلقائي", "mixed"), ("العربية", "ar"), ("الإنجليزية", "en"), ("الفرنسية", "fr"), ("الإسبانية", "es"),
         ("الألمانية", "de"), ("التركية", "tr"), ("الأردية", "ur"), ("الهندية", "hi"), ("الفارسية", "fa"),
         ("الإندونيسية", "id"), ("البنغالية", "bn"), ("الفلبينية", "tl"), ("الروسية", "ru"), ("الصينية", "zh"),
         ("اليابانية", "ja"), ("الكورية", "ko"), ("الإيطالية", "it"), ("البرتغالية", "pt")]

QSS = """
* { font-family: "IBM Plex Sans Arabic"; font-size: 14px; color: #16302F; }
QMainWindow, QDialog, QMessageBox { background: #EEF2F0; }
QLabel#brand { font-size: 21px; font-weight: 600; }
QLabel#heading { font-size: 17px; font-weight: 600; }
QLabel#muted, QLabel#fileStatus { color: #55676A; font-size: 13px; }
QLabel#fileName { font-weight: 500; }
QLabel#fileStatus[state="done"] { color: #1F6B40; }
QLabel#fileStatus[state="error"] { color: #A3271F; }
QLabel#fileStatus[state="running"] { color: #8A4B08; }
QLabel#notice { background: #FBEBD3; color: #6B3A05; padding: 9px 12px; border-radius: 6px; }
QFrame#panel { background: #FFFFFF; border: 1px solid #D3DCD9; border-radius: 8px; }
QFrame#drop { background: #FFFFFF; border: 2px dashed #9DB3AE; border-radius: 8px; }
QFrame#drop[hot="true"] { border-color: #0E5A55; background: #E2EFEC; }
QListWidget { background: transparent; border: none; outline: none; }
QListWidget::item { border-bottom: 1px solid #E4EAE8; }
QListWidget::item:selected { background: #DCEBE7; }
QListWidget:focus { border: 1px solid #0E5A55; border-radius: 6px; }
QTextEdit { background: #FFFFFF; border: 1px solid #D3DCD9; border-radius: 8px; padding: 14px 18px; font-size: 17px;
            selection-background-color: #BFDDD6; selection-color: #16302F; }
QTextEdit:focus { border-color: #0E5A55; }
QLineEdit, QComboBox { background: #FFFFFF; border: 1px solid #A9BAB6; border-radius: 6px; padding: 6px 10px; min-height: 22px; }
QLineEdit:focus, QComboBox:focus { border: 2px solid #0E5A55; padding: 5px 9px; }
QComboBox::drop-down { border: none; width: 26px; subcontrol-origin: padding; subcontrol-position: right center; }
QComboBox::down-arrow { image: url(@ARROW@); width: 12px; height: 12px; }
QComboBox QAbstractItemView { background: #FFFFFF; border: 1px solid #A9BAB6; selection-background-color: #DCEBE7; selection-color: #16302F; outline: none; }
QPushButton { background: #FFFFFF; border: 1px solid #A9BAB6; border-radius: 6px; padding: 7px 15px; min-height: 22px; }
QPushButton:hover { background: #E8F0EE; border-color: #6F8C86; }
QPushButton:pressed { background: #D5E4E0; }
QPushButton:focus { border: 2px solid #0E5A55; padding: 6px 14px; }
QPushButton:disabled { color: #8C9A97; background: #F4F6F5; border-color: #D9E0DE; }
QPushButton#primary { background: #0E5A55; border-color: #0E5A55; color: #FFFFFF; font-size: 16px; font-weight: 600; min-height: 30px; }
QPushButton#primary:hover { background: #0A4743; }
QPushButton#primary:focus { border: 2px solid #D98A2B; }
QPushButton#primary:disabled { background: #B4C6C2; border-color: #B4C6C2; color: #FFFFFF; }
QPushButton#primary[danger="true"] { background: #FFFFFF; color: #A3271F; border-color: #A3271F; }
QPushButton#primary[danger="true"]:hover { background: #FBECEA; }
QPushButton#link { background: transparent; border: none; color: #0E5A55; font-weight: 500; padding: 4px 8px; }
QPushButton#link:hover { background: #DCEBE7; }
QPushButton#link:disabled { color: #8C9A97; }
QPushButton#link:focus { border: 2px solid #0E5A55; border-radius: 6px; padding: 2px 6px; }
QCheckBox { spacing: 8px; padding: 2px; border: 1px solid transparent; border-radius: 4px; }
QCheckBox:focus { border-color: #0E5A55; }
QProgressBar { background: #DCE4E2; border: none; border-radius: 3px; max-height: 6px; min-height: 6px; }
QProgressBar::chunk { background: #C97A1E; border-radius: 3px; }
QSplitter::handle { background: transparent; }
QToolTip { background: #16302F; color: #FFFFFF; border: none; padding: 5px 8px; }
QScrollBar:vertical { background: transparent; width: 11px; margin: 2px; }
QScrollBar::handle:vertical { background: #B5C4C0; border-radius: 3px; min-height: 32px; }
QScrollBar::handle:vertical:hover { background: #8AA19B; }
QScrollBar::add-line, QScrollBar::sub-line { height: 0; }
"""


def resource(name: str) -> Path:
    base = Path(sys._MEIPASS) if getattr(sys, "frozen", False) else Path(__file__).resolve().parents[1]
    return base / "assets" / name


@dataclass
class Job:
    id: int
    path: Path
    state: str = "waiting"  # waiting running done error cancelled
    status: str = "في الانتظار"
    duration: float = 0.0
    segs: list[Segment] = field(default_factory=list)
    text: str | None = None  # نص عدّله المستخدم
    dirty: bool = False
    saved: list[Path] = field(default_factory=list)
    warn: str = ""
    allowed: set[Path] = field(default_factory=set)  # ملفات وافق المستخدم على استبدالها
    row: "Row" = None

    def paras(self):
        return retime_paragraphs(self.segs, self.text) if self.text is not None else paragraphs(self.segs)

    def timed(self):
        return retime_segments(self.segs, self.text) if self.text is not None else self.segs


class Settings:
    path = engine.local_dir() / "settings.json"
    defaults = {"lang": "mixed", "terms": "", "docx": True, "txt": False, "srt": False, "stamps": False,
                "folder": "", "model": ""}

    def __init__(self):
        self.d = dict(self.defaults)
        try:
            raw = json.loads(self.path.read_text(encoding="utf-8"))
            self.d.update({k: v for k, v in raw.items() if type(v) is type(self.defaults.get(k))})
        except (OSError, ValueError, AttributeError):
            pass

    def set(self, k, v):
        self.d[k] = v
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(self.d, ensure_ascii=False, indent=1), encoding="utf-8")
            os.replace(tmp, self.path)
        except OSError:
            traceback.print_exc()


class ElidedLabel(QLabel):
    def __init__(self, text=""):
        super().__init__()
        self.full = ""
        self.setAlignment(Qt.AlignRight | Qt.AlignAbsolute | Qt.AlignVCenter)  # حتى الاسم الإنجليزي يبدأ من اليمين
        self.set_full(text)

    def set_full(self, t):
        self.full = t
        self.setToolTip(t)
        self._fit()

    def _fit(self):
        self.setText(QFontMetrics(self.font()).elidedText(self.full, Qt.ElideMiddle, max(40, self.width())))

    def resizeEvent(self, e):
        super().resizeEvent(e)
        self._fit()

    def minimumSizeHint(self):
        return QSize(40, super().minimumSizeHint().height())


class Row(QWidget):
    def __init__(self, job: Job):
        super().__init__()
        lay = QVBoxLayout(self)
        lay.setContentsMargins(12, 9, 12, 9)
        lay.setSpacing(3)
        self.name = ElidedLabel(job.path.name)
        self.name.setObjectName("fileName")
        self.status = QLabel()
        self.status.setObjectName("fileStatus")
        self.status.setWordWrap(True)
        self.bar = QProgressBar(textVisible=False, maximum=1000)
        for w in (self.name, self.status, self.bar):
            lay.addWidget(w)
        self.refresh(job)

    def refresh(self, job: Job):
        self.status.setText(job.status)
        self.status.setProperty("state", job.state)
        self.status.style().unpolish(self.status)
        self.status.style().polish(self.status)
        self.bar.setVisible(job.state == "running")
        self.setAccessibleName(f"{job.path.name}: {job.status}")


class DropFrame(QFrame):
    def __init__(self, browse):
        super().__init__(objectName="drop")
        lay = QVBoxLayout(self)
        lay.setContentsMargins(20, 28, 20, 28)
        lay.setSpacing(10)
        lay.addStretch()
        t = QLabel("اسحب المقاطع إلى هنا", objectName="heading", alignment=Qt.AlignCenter)
        s = QLabel("ملفات صوت أو فيديو، ومنها تسجيلات واتساب", objectName="muted", alignment=Qt.AlignCenter, wordWrap=True)
        b = self.button = QPushButton("اختيار ملفات")
        b.clicked.connect(browse)
        lay.addWidget(t)
        lay.addWidget(s)
        lay.addSpacing(4)
        lay.addWidget(b, alignment=Qt.AlignCenter)
        lay.addStretch()


class Editor(QTextEdit):
    def __init__(self):
        super().__init__(acceptRichText=False)
        self.setAcceptDrops(False)
        self.shown: list[str] = []

    def show_blocks(self, blocks: list[str]):
        """يحدّث الفقرات المتغيرة فقط حتى لا يقفز التمرير أثناء التفريغ."""
        keep = 0
        while keep < min(len(blocks), len(self.shown)) and blocks[keep] == self.shown[keep]:
            keep += 1
        if keep == len(blocks) == len(self.shown):
            return
        bar = self.verticalScrollBar()
        follow = bar.value() >= bar.maximum() - 30
        doc = self.document()
        cur = QTextCursor(doc)
        if keep == 0:
            doc.clear()
        else:
            cur.setPosition(doc.findBlockByNumber(keep - 1).position() + len(doc.findBlockByNumber(keep - 1).text()))
            cur.movePosition(QTextCursor.End, QTextCursor.KeepAnchor)
            cur.removeSelectedText()
        for i, b in enumerate(blocks[keep:], keep):
            f = QTextBlockFormat()
            f.setLayoutDirection(Qt.RightToLeft if is_rtl(b) else Qt.LeftToRight)
            f.setLineHeight(155, QTextBlockFormat.ProportionalHeight.value)
            f.setBottomMargin(14)
            if i:
                cur.insertBlock(f)
            else:
                cur.setBlockFormat(f)
            cur.insertText(b)
        self.shown = list(blocks)
        doc.clearUndoRedoStacks()
        if follow and keep:
            bar.setValue(bar.maximum())


class ModelDialog(QDialog):
    prog = Signal(float, float)
    ended = Signal(str)

    def __init__(self, parent, current: Path | None):
        super().__init__(parent)
        self.setWindowTitle("نموذج التفريغ")
        self.setMinimumWidth(500)
        self.result_path: Path | None = None
        self.stop = threading.Event()
        self.thread: threading.Thread | None = None
        lay = QVBoxLayout(self)
        lay.setContentsMargins(24, 22, 24, 20)
        lay.setSpacing(12)
        lay.addWidget(QLabel("النموذج جاهز" if current else "النموذج غير موجود على هذا الجهاز", objectName="heading"))
        info = QLabel(("مكانه الحالي:\n\u2066" + str(current) + "\u2069") if current else
                      "يحتاج التطبيق إلى ملف النموذج مرة واحدة فقط (نحو 2.9 جيجابايت)، وبعدها يعمل بلا إنترنت. "
                      "مقاطعك لا تُرفع إلى أي مكان.", wordWrap=True)
        info.setTextInteractionFlags(Qt.TextSelectableByMouse)
        lay.addWidget(info)
        self.msg = QLabel("", objectName="muted", wordWrap=True)
        self.bar = QProgressBar(textVisible=False, maximum=1000)
        self.bar.hide()
        self.msg.hide()
        lay.addWidget(self.bar)
        lay.addWidget(self.msg)
        row = QHBoxLayout()
        self.dl = QPushButton("تحميل النموذج (2.9 جيجابايت)")
        self.pick = QPushButton("اختيار مجلد موجود لدي")
        self.no = QPushButton("إغلاق")
        self.dl.setVisible(current is None)
        self.dl.clicked.connect(self.download)
        self.pick.clicked.connect(self.choose)
        self.no.clicked.connect(self.reject)
        for b in (self.dl, self.pick):
            row.addWidget(b)
        row.addStretch()
        row.addWidget(self.no)
        lay.addLayout(row)
        self.prog.connect(self._progress)
        self.ended.connect(self._ended)

    def _say(self, t):
        self.msg.setText(t)
        self.msg.show()

    def choose(self):
        d = QFileDialog.getExistingDirectory(self, "اختر مجلد النموذج")
        if not d:
            return
        if r := engine.resolve_model(d):
            self.result_path = r
            self.accept()
        else:
            self._say("لم أجد النموذج في هذا المجلد. المجلد الصحيح يحتوي على ملف model.bin وملف config.json.")

    def download(self):
        dest = engine.app_dir() / "model"
        try:
            dest.mkdir(exist_ok=True)
            probe = dest / ".w"
            probe.touch()
            probe.unlink()
        except OSError:
            dest = engine.local_dir() / "model"
        self.dest = dest
        self.stop.clear()
        self.dl.setEnabled(False)
        self.pick.setEnabled(False)
        self.no.setText("إيقاف التحميل")
        self.bar.show()
        self._say("بدء التحميل…")

        def work():
            try:
                engine.download_model(dest, lambda a, b: self.prog.emit(a, b), self.stop.is_set)
                self.ended.emit("توقف التحميل. يمكنك إكماله لاحقًا من حيث توقف." if self.stop.is_set() else "")
            except engine.UserError as e:
                self.ended.emit(str(e))
            except Exception:
                traceback.print_exc()
                self.ended.emit("فشل التحميل لسبب غير متوقع. حاول مرة أخرى.")

        self.thread = threading.Thread(target=work, daemon=True)
        self.thread.start()

    def _progress(self, a, b):
        self.bar.setValue(int(a / b * 1000))
        self._say(f"حُمّل {a / 1e9:.2f} من {b / 1e9:.2f} جيجابايت")

    def _ended(self, err):
        self.thread = None
        if not err:
            self.result_path = self.dest
            self.accept()
            return
        self._say(err)
        self.dl.setEnabled(True)
        self.pick.setEnabled(True)
        self.no.setText("إغلاق")

    def reject(self):
        if self.thread:
            self.stop.set()
            self._say("جارٍ إيقاف التحميل…")
        else:
            super().reject()


class Window(QMainWindow):
    def __init__(self):
        super().__init__()
        self.cfg = Settings()
        self.jobs: list[Job] = []
        self.current: Job | None = None
        self.running: Job | None = None
        self.queue: list[Job] = []
        self.next_id = 1
        self.loading = False
        self.phase = ""
        self.ctl = Controller(self)
        self.ctl.message.connect(self.on_message)
        self.setWindowTitle(APP)
        self.setAcceptDrops(True)
        self.resize(1120, 760)
        self.setMinimumSize(860, 600)
        self._build()
        self.live = QTimer(self, interval=400, singleShot=True)
        self.live.timeout.connect(self._show_live)
        QShortcut(QKeySequence.Save, self, self.save_current)
        QShortcut(QKeySequence.Open, self, self.browse)
        self._sync()
        self.drop.button.setFocus()

    # ---------------------------------------------------------- البناء
    def _build(self):
        root = QWidget()
        self.setCentralWidget(root)
        outer = QVBoxLayout(root)
        outer.setContentsMargins(20, 14, 20, 18)
        outer.setSpacing(12)
        top = QHBoxLayout()
        top.addWidget(QLabel(APP, objectName="brand"))
        top.addSpacing(12)
        self.device = QLabel("كل المعالجة تتم على جهازك", objectName="muted")
        top.addWidget(self.device)
        top.addStretch()
        mb = QPushButton("النموذج", objectName="link")
        mb.clicked.connect(self.model_dialog)
        top.addWidget(mb)
        outer.addLayout(top)
        self.notice = QLabel("", objectName="notice", wordWrap=True)
        self.notice.hide()
        outer.addWidget(self.notice)

        split = QSplitter(Qt.Horizontal, childrenCollapsible=False)
        split.setHandleWidth(16)
        outer.addWidget(split, 1)

        side = QWidget()
        s = QVBoxLayout(side)
        s.setContentsMargins(0, 0, 0, 0)
        s.setSpacing(12)
        self.stack = QStackedWidget()
        self.drop = DropFrame(self.browse)
        self.stack.addWidget(self.drop)
        panel = QFrame(objectName="panel")
        pl = QVBoxLayout(panel)
        pl.setContentsMargins(6, 6, 6, 6)
        self.list = QListWidget(horizontalScrollBarPolicy=Qt.ScrollBarAlwaysOff,
                                verticalScrollMode=QListWidget.ScrollPerPixel)
        self.list.setAccessibleName("قائمة الملفات")
        self.list.currentRowChanged.connect(self.select)
        QShortcut(QKeySequence.Delete, self.list, self.remove, context=Qt.WidgetShortcut)
        pl.addWidget(self.list, 1)
        r = QHBoxLayout()
        self.add_b = QPushButton("إضافة ملفات", objectName="link")
        self.add_b.clicked.connect(self.browse)
        self.del_b = QPushButton("إزالة المحدد", objectName="link")
        self.del_b.clicked.connect(self.remove)
        r.addWidget(self.add_b)
        r.addStretch()
        r.addWidget(self.del_b)
        pl.addLayout(r)
        self.stack.addWidget(panel)
        s.addWidget(self.stack, 1)

        self.opts = QWidget()
        o = QVBoxLayout(self.opts)
        o.setContentsMargins(0, 0, 0, 0)
        o.setSpacing(6)
        self.lang = QComboBox()
        for name, code in LANGS:
            self.lang.addItem(name, code)
        self.lang.setCurrentIndex(max(0, self.lang.findData(self.cfg.d["lang"])))
        self.lang.currentIndexChanged.connect(lambda: self.cfg.set("lang", self.lang.currentData()))
        self.terms = QLineEdit(self.cfg.d["terms"], maxLength=engine.TERMS_MAX)
        self.terms.setPlaceholderText("مثل: سابك، رهف، GitHub، deadline")
        self.terms.editingFinished.connect(lambda: self.cfg.set("terms", self.terms.text()))
        for label, w in (("لغة المقطع", self.lang), ("أسماء ومصطلحات متوقعة (اختياري)", self.terms)):
            l = QLabel(label)
            l.setBuddy(w)
            w.setAccessibleName(label)
            o.addWidget(l)
            o.addWidget(w)
            o.addSpacing(4)
        o.addWidget(QLabel("صيغة الحفظ"))
        fr = QHBoxLayout()
        self.checks = {}
        for key, name in (("docx", "Word"), ("txt", "نص txt"), ("srt", "ترجمة srt")):
            c = QCheckBox(name, checked=self.cfg.d[key])
            c.toggled.connect(lambda v, k=key: self._format(k, v))
            self.checks[key] = c
            fr.addWidget(c)
        fr.addStretch()
        o.addLayout(fr)
        self.stamps = QCheckBox("إظهار التوقيت داخل النص", checked=self.cfg.d["stamps"])
        self.stamps.toggled.connect(self._stamps)
        o.addWidget(self.stamps)
        fd = QHBoxLayout()
        self.folder = ElidedLabel()
        self.folder.setObjectName("muted")
        self.folder_b = QPushButton("تغيير", objectName="link")
        self.folder_b.clicked.connect(self.choose_folder)
        self.beside_b = QPushButton("بجانب المقطع", objectName="link")
        self.beside_b.clicked.connect(lambda: self._folder(""))
        fd.addWidget(self.folder, 1)
        fd.addWidget(self.beside_b)
        fd.addWidget(self.folder_b)
        o.addLayout(fd)
        s.addWidget(self.opts)
        self.go = QPushButton("تحويل", objectName="primary")
        self.go.clicked.connect(self.toggle)
        s.addWidget(self.go)
        split.addWidget(side)

        main = QWidget()
        m = QVBoxLayout(main)
        m.setContentsMargins(0, 0, 0, 0)
        m.setSpacing(8)
        self.title = ElidedLabel("النص")
        self.title.setObjectName("heading")
        self.meta = QLabel("", objectName="muted", wordWrap=True)
        self.editor = Editor()
        self.editor.setAccessibleName("النص المفرّغ")
        self.editor.setPlaceholderText("يظهر النص هنا أثناء التحويل، ويمكنك تعديله بعد الانتهاء.")
        self.editor.textChanged.connect(self._edited)
        m.addWidget(self.title)
        m.addWidget(self.meta)
        m.addWidget(self.editor, 1)
        b = QHBoxLayout()
        self.copy_b = QPushButton("نسخ النص")
        self.copy_b.clicked.connect(self.copy)
        self.save_b = QPushButton("حفظ")
        self.save_b.clicked.connect(self.save_current)
        self.open_b = QPushButton("فتح مجلد النتائج")
        self.open_b.clicked.connect(self.open_folder)
        self.flash = QLabel("", objectName="muted")
        for w in (self.copy_b, self.save_b, self.open_b):
            b.addWidget(w)
        b.addWidget(self.flash, 1)
        m.addLayout(b)
        split.addWidget(main)
        split.setSizes([360, 720])
        split.setStretchFactor(1, 1)
        side.setMinimumWidth(310)
        main.setMinimumWidth(420)
        self._folder(self.cfg.d["folder"])

    # ---------------------------------------------------------- الإعدادات
    def _format(self, k, v):
        if not any(c.isChecked() for c in self.checks.values()):
            self.checks[k].setChecked(True)  # صيغة واحدة على الأقل
            self.say("لا بد من صيغة حفظ واحدة على الأقل")
            return
        self.cfg.set(k, v)

    def _folder(self, p):
        self.cfg.set("folder", p)
        self.folder.set_full(f"الحفظ في: \u2068{p}\u2069" if p else "الحفظ بجانب المقطع")
        self.beside_b.setVisible(bool(p))

    def choose_folder(self):
        d = QFileDialog.getExistingDirectory(self, "اختر مجلد حفظ النتائج", self.cfg.d["folder"])
        if d:
            self._folder(str(Path(d)))

    def _stamps(self, v):
        self._stash()
        self.cfg.set("stamps", v)
        self._render()

    def formats(self):
        return [k for k, c in self.checks.items() if c.isChecked()]

    def out_folder(self):
        return Path(self.cfg.d["folder"]) if self.cfg.d["folder"] else None

    def say(self, t):
        self.flash.setText(t)
        QTimer.singleShot(6000, lambda: self.flash.text() == t and self.flash.setText(""))

    def warn(self, title, text):
        QMessageBox(QMessageBox.Warning, title, text, QMessageBox.Ok, self).exec()

    def ask(self, title, text, buttons):
        """buttons: [(نص، قيمة)]، والأخير هو الإلغاء."""
        box = QMessageBox(QMessageBox.Question, title, text, QMessageBox.NoButton, self)
        made = [(box.addButton(t, QMessageBox.RejectRole if i == len(buttons) - 1 else QMessageBox.AcceptRole), v)
                for i, (t, v) in enumerate(buttons)]
        box.setEscapeButton(made[-1][0])
        box.exec()
        return next((v for b, v in made if b is box.clickedButton()), buttons[-1][1])

    # ---------------------------------------------------------- الملفات
    def browse(self):
        pats = " ".join("*" + e for e in sorted(EXTS))
        files, _ = QFileDialog.getOpenFileNames(self, "اختر المقاطع", "", f"صوت وفيديو ({pats});;كل الملفات (*)")
        self.add([Path(f) for f in files])

    def dragEnterEvent(self, e):
        if any(u.isLocalFile() for u in e.mimeData().urls()):
            e.setDropAction(Qt.CopyAction)
            e.accept()
            self._hot(True)

    def dragLeaveEvent(self, e):
        self._hot(False)

    def dropEvent(self, e):
        self._hot(False)
        e.setDropAction(Qt.CopyAction)
        e.accept()
        paths = [Path(u.toLocalFile()) for u in e.mimeData().urls() if u.isLocalFile()]
        QTimer.singleShot(0, lambda: self.add(paths))

    def _hot(self, v):
        self.drop.setProperty("hot", v)
        self.drop.style().unpolish(self.drop)
        self.drop.style().polish(self.drop)

    def add(self, paths):
        bad, have, first = [], {j.path for j in self.jobs}, None
        for p in paths:
            p = Path(os.path.abspath(p))
            for f in (sorted(x for x in p.iterdir() if x.suffix.lower() in EXTS) if p.is_dir() else [p]):
                if f in have:
                    continue
                if f.suffix.lower() not in EXTS:
                    bad.append(f.name)
                    continue
                have.add(f)
                job = Job(self.next_id, f)
                self.next_id += 1
                job.row = Row(job)
                self.jobs.append(job)
                it = QListWidgetItem()
                self.list.addItem(it)
                self.list.setItemWidget(it, job.row)
                self._fit_row(job)
                first = first or job
                if self.running:
                    self._status(job, "waiting", "أُضيف، ويُحوَّل في الدفعة التالية")
        if first and not self.running:
            self.list.setCurrentRow(self.jobs.index(first))
        self._sync()
        if bad:
            self.warn("ملفات غير مدعومة", "لم تُضف هذه الملفات لأنها ليست صوتًا أو فيديو مدعومًا:\n" + "\n".join(f"\u2068{b}\u2069" for b in bad[:8]))

    def _fit_row(self, job):
        it = self.list.item(self.jobs.index(job))
        it.setData(Qt.AccessibleTextRole, f"{job.path.name}: {job.status}")
        w = max(200, self.list.viewport().width())
        h = job.row.layout().heightForWidth(w)
        it.setSizeHint(QSize(w - 4, h if h > 0 else job.row.sizeHint().height()))

    def resizeEvent(self, e):
        super().resizeEvent(e)
        for j in self.jobs:
            self._fit_row(j)

    def remove(self):
        j = self.current
        if not j or j is self.running or j in self.queue:
            return
        self._stash()
        if j.dirty and self.ask("تعديلات غير محفوظة", "عدّلت هذا النص ولم تحفظه. هل تزيله من القائمة؟",
                                [("إزالة دون حفظ", True), ("رجوع", False)]) is False:
            return
        i = self.jobs.index(j)
        self.current = None
        self.jobs.pop(i)
        self.list.blockSignals(True)
        self.list.takeItem(i)
        self.list.blockSignals(False)
        self.select(self.list.currentRow())

    # ---------------------------------------------------------- عرض النص
    def select(self, row):
        self._stash()
        self.current = self.jobs[row] if 0 <= row < len(self.jobs) else None
        self._render()
        self._sync()

    def _stash(self):
        """يحفظ تعديلات المحرر في الملف المعروض."""
        j = self.current
        if j and j is not self.running and self.editor.document().isModified():
            j.text = self.editor.toPlainText()
            j.dirty = True
            self.editor.document().setModified(False)

    def _edited(self):
        if self.current and self.editor.document().isModified() and not self.current.dirty:
            self.save_b.setText("حفظ التعديلات")

    def _render(self):
        j = self.current
        self.editor.blockSignals(True)
        self.editor.shown = []
        self.editor.clear()
        if j:
            self.editor.show_blocks(render_blocks(j.paras(), self.stamps.isChecked()))
            self.editor.verticalScrollBar().setValue(0)
        self.editor.document().setModified(False)
        self.editor.blockSignals(False)

    def _show_live(self):
        j = self.current
        if j and j is self.running:
            self.editor.blockSignals(True)
            self.editor.show_blocks(render_blocks(j.paras(), self.stamps.isChecked()))
            self.editor.document().setModified(False)
            self.editor.blockSignals(False)

    def _sync(self):
        j, busy = self.current, self.running is not None
        self.stack.setCurrentIndex(1 if self.jobs else 0)
        self.opts.setEnabled(not busy)
        self.go.setText("إلغاء" if busy else "تحويل")
        self.go.setEnabled(bool(self.jobs))
        self.go.setProperty("danger", busy)
        self.go.style().unpolish(self.go)
        self.go.style().polish(self.go)
        live = j is not None and j is self.running
        has = bool(j and j.segs) and not live
        self.editor.setReadOnly(not has)
        self.copy_b.setEnabled(bool(j and j.segs))
        self.save_b.setEnabled(has)
        self.save_b.setText("حفظ التعديلات" if j and j.dirty else "حفظ")
        self.open_b.setEnabled(bool(j))
        self.del_b.setEnabled(bool(j) and not live and j not in self.queue)
        self.title.set_full(j.path.name if j else "النص")
        bits = []
        if j:
            if j.duration:
                bits.append(f"المدة {clock(j.duration)}")
            if j.saved:
                bits.append("حُفظ باسم " + "، ".join(f"\u2068{p.name}\u2069" for p in j.saved))
            if j.warn:
                bits.append(j.warn)
            if j.state == "done" and not j.segs:
                bits.append("لم يُعثر على كلام في هذا المقطع")
        self.meta.setText("  ·  ".join(bits))
        self.meta.setVisible(bool(bits))

    def _status(self, job, state, text):
        job.state, job.status = state, text
        job.row.refresh(job)
        self._fit_row(job)

    # ---------------------------------------------------------- النموذج
    def model_dialog(self) -> Path | None:
        if self.running:
            self.say("انتظر انتهاء التحويل أو ألغه أولًا")
            return None
        d = ModelDialog(self, engine.find_model(self.cfg.d["model"]))
        if d.exec() and d.result_path:
            self.cfg.set("model", str(d.result_path))
            self.say("النموذج جاهز")
            return d.result_path
        return None

    # ---------------------------------------------------------- التشغيل
    def toggle(self):
        if self.running:
            self.cancel()
        else:
            self.start()

    def start(self):
        self._stash()
        todo = [j for j in self.jobs if j.state != "done"]
        if not todo:
            j = self.current
            if not j or not self.ask("إعادة التحويل", f"كل الملفات محوّلة. هل تعيد تحويل \u2068{j.path.name}\u2069 بالإعدادات الحالية؟"
                                     + ("\nستفقد تعديلاتك غير المحفوظة عليه." if j.dirty else ""),
                                     [("إعادة التحويل", True), ("إلغاء", False)]):
                return
            todo = [j]
        self.cfg.set("terms", self.terms.text())
        if self.out_folder() and not self.out_folder().is_dir():
            self.warn("مجلد الحفظ غير موجود", "مجلد الحفظ الذي اخترته لم يعد موجودًا. اختر مجلدًا آخر.")
            return
        self.model = engine.find_model(self.cfg.d["model"]) or self.model_dialog()
        if not self.model:
            return
        clash = {}
        for j in todo:
            j.allowed = set()
            for p in exporters.targets(j.path, self.out_folder(), self.formats()).values():
                if p.exists():
                    clash[p] = j
        if clash:
            names = "\n".join(f"\u2068{p.name}\u2069" for p in list(clash)[:6]) + (f"\nو{len(clash) - 6} غيرها" if len(clash) > 6 else "")
            a = self.ask("توجد نتائج سابقة", f"هذه الملفات موجودة في مجلد الحفظ:\n{names}\n\nماذا أفعل بها؟",
                         [("حفظ بأسماء جديدة", "new"), ("استبدالها", "over"), ("إلغاء", None)])
            if a is None:
                return
            if a == "over":
                for p, j in clash.items():
                    j.allowed.add(p)
        self.queue = todo
        for j in todo:
            self._status(j, "waiting", "في الانتظار")
        self.notice.hide()
        awake(True)
        self._next()

    def _next(self):
        if not self.queue:
            self.running = None
            awake(False)
            self._sync()
            return
        j = self.running = self.queue.pop(0)
        j.segs, j.text, j.dirty, j.saved, j.warn, j.duration = [], None, False, [], "", 0.0
        self.phase = "جارٍ التجهيز…"
        self._status(j, "running", self.phase if self.ctl.device else "جارٍ تشغيل النموذج…")
        j.row.bar.setRange(0, 0)
        self.current = j
        self.list.blockSignals(True)
        self.list.setCurrentRow(self.jobs.index(j))
        self.list.blockSignals(False)
        self._render()
        self._sync()
        self.ctl.submit(self.model, (j.id, str(j.path), self.lang.currentData(), self.terms.text()))

    def cancel(self):
        for j in self.queue:
            self._status(j, "cancelled", "لم يُحوَّل")
        self.queue = []
        self._status(self.running, "running", "جارٍ الإلغاء…")
        self.go.setEnabled(False)
        self.ctl.cancel()

    def on_message(self, m):
        kind, j = m[0], self.running
        if kind == "ready":
            if m[1] == "cuda":
                self.device.setText("يعمل على كرت الشاشة")
            else:
                self.device.setText("يعمل على المعالج")
                self.notice.setText(f"{m[2]}، لذلك يعمل التحويل على المعالج. النتيجة متقاربة لكن الوقت أطول بكثير.")
                self.notice.show()
            return
        if kind == "fatal":
            self.queue = []
            if j:
                self._status(j, "error", m[1])
            self._next()
            return
        if not j or (len(m) > 1 and kind != "loading" and m[1] != j.id):
            return
        if self.go.isEnabled() is False and kind in ("decoding", "started", "segment", "restart"):
            return  # أُلغي، ننتظر التأكيد فقط
        if kind == "decoding":
            self._status(j, "running", "جارٍ قراءة الصوت…")
        elif kind == "started":
            j.duration, j.warn = m[2], m[3] or ""
            j.row.bar.setRange(0, 1000)
            self._status(j, "running", "جارٍ التفريغ 0%")
            self._sync()
        elif kind == "segment":
            _, _, a, b, text, pos = m
            if text:
                j.segs.append(Segment(a, b, text))
                if not self.live.isActive():
                    self.live.start()
            f = min(1.0, pos / j.duration)
            j.row.bar.setValue(int(f * 1000))
            j.row.status.setText(f"جارٍ التفريغ {int(f * 100)}%  ·  {clock(pos)} من {clock(j.duration)}")
        elif kind == "restart":
            j.segs = []
            self._show_live()
            self._status(j, "running", "إعادة المحاولة على المعالج…")
        elif kind == "error":
            self._status(j, "error", m[2])
            self._next()
        elif kind == "cancelled":
            self.live.stop()
            self._show_live()
            self._status(j, "cancelled", "أُلغي. ما ظهر من النص لم يُحفظ." if j.segs else "أُلغي")
            self._next()
        elif kind == "done":
            self.live.stop()
            self._show_live()
            took = m[2]
            err = self._write(j)
            self._status(j, "error" if err else "done", err or (f"تم خلال {clock(took)}" + ("" if j.segs else "، ولم يُعثر على كلام")))
            self._next()

    # ---------------------------------------------------------- الحفظ
    def _write(self, j: Job) -> str | None:
        """يحفظ بالصيغ المختارة. يعيد رسالة خطأ أو None."""
        paras, segs = j.paras(), j.timed()
        saved, failed = [], None
        for fmt, p in exporters.targets(j.path, self.out_folder(), self.formats()).items():
            kw = dict(title=j.path.stem, duration=j.duration, paras=paras, segs=segs, stamps=self.stamps.isChecked())
            try:
                try:
                    saved.append(exporters.save(p, fmt, overwrite=p in j.allowed, **kw))
                except PermissionError:
                    if p not in j.allowed:
                        raise
                    saved.append(exporters.save(p, fmt, overwrite=False, **kw))
                    j.warn = f"الملف \u2068{p.name}\u2069 مفتوح في برنامج آخر، فحُفظت النتيجة باسم جديد"
            except PermissionError:
                failed = "انتهى التفريغ لكن تعذّر الحفظ في هذا المجلد لعدم وجود صلاحية. اختر مجلدًا آخر ثم اضغط حفظ."
            except OSError as e:
                traceback.print_exc()
                failed = ("انتهى التفريغ لكن القرص ممتلئ. وفّر مساحة ثم اضغط حفظ." if e.errno == 28 else
                          "انتهى التفريغ لكن تعذّر الحفظ. اختر مجلدًا آخر ثم اضغط حفظ.")
        j.allowed = set()
        if saved:
            j.saved = saved
        if not failed:
            j.dirty = False
        return failed

    def save_current(self):
        j = self.current
        if not j or not j.segs or j is self.running:
            return
        self._stash()
        tg = [p for p in exporters.targets(j.path, self.out_folder(), self.formats()).values() if p.exists()]
        j.allowed = set()
        if tg:
            a = self.ask("الملف موجود", "يوجد ملف بهذا الاسم:\n" + "\n".join(f"\u2068{p.name}\u2069" for p in tg),
                         [("استبداله", "over"), ("حفظ باسم جديد", "new"), ("إلغاء", None)])
            if a is None:
                return
            if a == "over":
                j.allowed = set(tg)
        err = self._write(j)
        if err:
            self.warn("لم يُحفظ الملف", err.replace("انتهى التفريغ لكن ", ""))
        else:
            if j.state == "error":
                self._status(j, "done", "تم الحفظ")
            self.say("تم الحفظ")
        self._sync()

    def copy(self):
        self._stash()
        QApplication.clipboard().setText(self.editor.toPlainText().replace("\n", "\n\n") if self.current.text is None
                                         else self.editor.toPlainText())
        self._sync()
        self.say("نُسخ النص")

    def open_folder(self):
        j = self.current
        if not j:
            return
        for p in j.saved:
            if p.exists():
                subprocess.Popen(f'explorer /select,"{p}"')
                return
        d = self.out_folder() or j.path.parent
        if d.is_dir():
            os.startfile(d)
        else:
            self.warn("المجلد غير موجود", "لم يعد هذا المجلد موجودًا.")

    def closeEvent(self, e):
        self._stash()
        if self.running and not self.ask("التحويل ما زال جاريًا", "إذا أغلقت التطبيق الآن فسيتوقف التحويل ولن يُحفظ نص المقطع الحالي.",
                                         [("إغلاق على أي حال", True), ("متابعة التحويل", False)]):
            return e.ignore()
        if any(j.dirty for j in self.jobs) and not self.ask("تعديلات غير محفوظة", "لديك تعديلات لم تُحفظ. هل تغلق دون حفظها؟",
                                                            [("إغلاق دون حفظ", True), ("رجوع", False)]):
            return e.ignore()
        self.ctl.stop()
        awake(False)
        e.accept()


def awake(on: bool):
    """يمنع سكون الجهاز أثناء التحويل الطويل."""
    ctypes.windll.kernel32.SetThreadExecutionState(0x80000001 if on else 0x80000000)


def run(args: list[str]) -> int:
    log = engine.local_dir() / "log.txt"
    log.parent.mkdir(parents=True, exist_ok=True)
    try:
        if log.exists() and log.stat().st_size > 2_000_000:
            log.unlink()
    except OSError:
        pass
    if getattr(sys, "frozen", False):
        sys.stdout = sys.stderr = open(log, "a", encoding="utf-8", errors="replace", buffering=1)
    ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Mufarregh.App")
    app = QApplication(sys.argv[:1])
    app.setStyle("Fusion")
    app.styleHints().setColorScheme(Qt.ColorScheme.Light)
    app.setLayoutDirection(Qt.RightToLeft)
    app.setApplicationName(APP)
    for f in resource("fonts").glob("*.ttf"):
        QFontDatabase.addApplicationFont(str(f))
    app.setFont(QFont("IBM Plex Sans Arabic", 10))
    app.setStyleSheet(QSS.replace("@ARROW@", resource("arrow.png").as_posix()))
    app.setWindowIcon(QIcon(str(resource("icon.ico"))))
    w = Window()

    def hook(t, v, tb):
        traceback.print_exception(t, v, tb)
        w.warn("خطأ غير متوقع", "حدث خطأ غير متوقع. احفظ نصوصك ثم أعد فتح التطبيق.\nالتفاصيل في:\n\u2066" + str(log) + "\u2069")

    sys.excepthook = hook
    w.show()
    if args:
        w.add([Path(a) for a in args if os.path.exists(a)])
    return app.exec()
