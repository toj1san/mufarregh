"""يولّد أيقونات التطبيق. يحتاج pillow."""
import struct, io
from pathlib import Path
from PIL import Image, ImageDraw
out = Path(__file__).resolve().parents[1] / "app/icons"; out.mkdir(exist_ok=True)
def icon(n):
    k = 16; s = n * k / 64; im = Image.new("RGBA", (n * k, n * k)); d = ImageDraw.Draw(im)
    d.rounded_rectangle([2*s, 2*s, 62*s, 62*s], 13*s, fill="#0E5A55")
    def line(a, b, c, e, col):
        d.rounded_rectangle([(a-2.5)*s, (b-2.5)*s, (c+2.5)*s, (e+2.5)*s], 2.5*s, fill=col)
    for x, h in ((52, 7), (43, 15), (34, 9)): line(x, 32-h, x, 32+h, "#F2B15C")
    for y, a in ((21, 11), (32, 14), (43, 11)): line(a, y, 24, y, "#FFFFFF")
    return im.resize((n, n), Image.LANCZOS)
def png(im): b = io.BytesIO(); im.save(b, "PNG"); return b.getvalue()
icon(32).save(out/"32x32.png"); icon(128).save(out/"128x128.png"); icon(512).save(out/"icon.png")
sz = [16, 24, 32, 48, 64, 256]; im = [png(icon(x)) for x in sz]; off = 6 + 16*len(sz); h = struct.pack("<HHH", 0, 1, len(sz)); b = b""
for x, p in zip(sz, im): h += struct.pack("<BBBBHHII", x % 256, x % 256, 0, 0, 1, 32, len(p), off + len(b)); b += p
(out/"icon.ico").write_bytes(h + b)
# صور المثبّت: مرسومة بمقاس مضاعف ثم مصغّرة
side = Image.new("RGB", (164*4, 314*4), "#0E5A55"); d = ImageDraw.Draw(side)
for i, h in enumerate((10, 22, 38, 26, 46, 30, 16)): d.rounded_rectangle([(26+i*17-3)*4, (120-h)*4, (26+i*17+3)*4, (120+h)*4], 12, fill="#F2B15C")
for i, w in enumerate((112, 112, 74)): d.rounded_rectangle([(138-w)*4, (196+i*18)*4, 138*4, (201+i*18)*4], 10, fill="#FFFFFF")
side.resize((164, 314), Image.LANCZOS).save(out/"sidebar.bmp")
head = Image.new("RGB", (150, 57), "#FFFFFF"); head.paste(icon(44), (6, 6), icon(44)); head.save(out/"header.bmp")
