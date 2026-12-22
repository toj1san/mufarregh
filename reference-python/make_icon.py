"""يرسم أيقونة التطبيق وسهم القوائم."""
import struct, sys
from pathlib import Path
from PySide6.QtCore import QBuffer, QByteArray, QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QGuiApplication, QImage, QPainter, QPen, QPolygonF
app = QGuiApplication(sys.argv); out = Path(__file__).resolve().parents[1] / "assets"
def png(im):
    ba = QByteArray(); b = QBuffer(ba); b.open(QBuffer.WriteOnly); im.save(b, "PNG"); return bytes(ba)
def icon(n):
    im = QImage(n, n, QImage.Format_ARGB32); im.fill(0); p = QPainter(im); p.setRenderHint(QPainter.Antialiasing); p.scale(n/64, n/64)
    p.setPen(Qt.NoPen); p.setBrush(QColor("#0E5A55")); p.drawRoundedRect(QRectF(2, 2, 60, 60), 13, 13)
    pen = QPen(QColor("#F2B15C"), 5, Qt.SolidLine, Qt.RoundCap); p.setPen(pen)      # موجة صوت من اليمين
    for x, h in ((52, 7), (43, 15), (34, 9)): p.drawLine(QPointF(x, 32-h), QPointF(x, 32+h))
    p.setPen(QPen(QColor("#FFFFFF"), 5, Qt.SolidLine, Qt.RoundCap))                 # تتحول إلى أسطر نص
    for y, a in ((21, 11), (32, 14), (43, 11)): p.drawLine(QPointF(a, y), QPointF(24, y))
    p.end(); return png(im)
sizes = [16, 24, 32, 48, 64, 128, 256]; imgs = [icon(s) for s in sizes]
head = struct.pack("<HHH", 0, 1, len(sizes)); off = 6 + 16*len(sizes); body = b""
for s, d in zip(sizes, imgs):
    head += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(d), off + len(body)); body += d
(out/"icon.ico").write_bytes(head + body)
im = QImage(24, 24, QImage.Format_ARGB32); im.fill(0); p = QPainter(im); p.setRenderHint(QPainter.Antialiasing)
p.setPen(QPen(QColor("#16302F"), 3, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin)); p.drawPolyline(QPolygonF([QPointF(5, 9), QPointF(12, 16), QPointF(19, 9)])); p.end()
(out/"arrow.png").write_bytes(png(im))
