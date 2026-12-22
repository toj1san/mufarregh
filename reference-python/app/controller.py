"""إدارة عملية التفريغ من جهة الواجهة: تشغيل، استقبال الرسائل، إلغاء فوري، وتعافٍ من الانهيار."""
from __future__ import annotations

import multiprocessing as mp
import time

from PySide6.QtCore import QObject, QTimer, Signal

from . import engine


class Controller(QObject):
    message = Signal(tuple)

    def __init__(self, parent=None):
        super().__init__(parent)
        self.ctx = mp.get_context("spawn")
        self.proc = self.conn = self.cancel_ev = None
        self.model = None
        self.force_cpu = False
        self.device = None
        self.job = None
        self.kill_at = 0.0
        self.timer = QTimer(self, interval=40)
        self.timer.timeout.connect(self._poll)

    def _spawn(self):
        self.conn, child = self.ctx.Pipe()
        self.cancel_ev = self.ctx.Event()
        log = engine.local_dir() / "log.txt"
        self.device = None
        self.proc = self.ctx.Process(target=engine.worker_main, daemon=True,
                                     args=(child, self.cancel_ev, str(self.model), self.force_cpu, str(log)))
        self.proc.start()
        child.close()
        self.timer.start()

    def submit(self, model, job):
        if str(model) != str(self.model):
            self.stop()
            self.model = model
            self.force_cpu = False
        if not (self.proc and self.proc.is_alive()):
            self._spawn()
        self.kill_at = 0
        self.cancel_ev.clear()
        self.job = job
        self.conn.send(job)

    def cancel(self):
        """يطلب التوقف بلطف، وإن لم يستجب خلال ثانيتين تُنهى العملية."""
        if self.job:
            self.cancel_ev.set()
            self.kill_at = time.monotonic() + 2

    def stop(self):
        self.timer.stop()
        if self.proc:
            if self.proc.is_alive():
                self.proc.terminate()
                self.proc.join(3)
            self.conn.close()
        self.proc = self.conn = self.job = None

    def _poll(self):
        try:
            for _ in range(200):
                if not self.conn or not self.conn.poll():
                    break
                m = self.conn.recv()
                if m[0] == "ready":
                    self.device = m[1]
                elif m[0] in ("done", "error", "cancelled", "fatal"):
                    self.job = None
                    self.kill_at = 0
                self.message.emit(m)
                if m[0] == "fatal":
                    self.stop()
                    return
        except (EOFError, OSError):
            pass
        if not self.proc:
            return
        if self.kill_at and self.job and time.monotonic() > self.kill_at:
            jid = self.job[0]
            self.stop()
            self.message.emit(("cancelled", jid))
        elif not self.proc.is_alive() and not (self.conn and self._pending()):
            self._crashed()

    def _pending(self) -> bool:
        try:
            return self.conn.poll()
        except (OSError, EOFError):
            return False

    def _crashed(self):
        job, cancelled = self.job, bool(self.kill_at)
        self.stop()
        if not job:
            return
        if cancelled:
            self.message.emit(("cancelled", job[0]))
        elif not self.force_cpu:  # انهيار داخل مكتبات الكرت: أعد المحاولة على المعالج
            self.force_cpu = True
            self.message.emit(("restart", job[0]))
            self.submit(self.model, job)
        else:
            self.message.emit(("error", job[0], "توقف محرك التفريغ فجأة. جرّب مرة أخرى، وإن تكرر فأعد تشغيل الجهاز."))
