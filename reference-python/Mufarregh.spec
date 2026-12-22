# PyInstaller: مجلد واحد فيه exe وملفاته. النموذج خارج الحزمة.
import sysconfig
from pathlib import Path
from PyInstaller.utils.hooks import collect_data_files, collect_dynamic_libs

sp = Path(sysconfig.get_paths()["purelib"])
# فُحصت العملية أثناء التفريغ: Whisper في ctranslate2 لا يحمّل إلا هذه الثلاثة
cuda = [(str(sp / "nvidia" / p), "cuda") for p in
        ("cublas/bin/cublas64_12.dll", "cublas/bin/cublasLt64_12.dll", "cudnn/bin/cudnn64_9.dll")]

a = Analysis(["main.py"], pathex=["."],
    binaries=cuda + collect_dynamic_libs("ctranslate2") + collect_dynamic_libs("onnxruntime"),
    datas=[("assets", "assets")] + collect_data_files("faster_whisper") + collect_data_files("docx"),
    excludes=["torch", "tkinter", "matplotlib", "scipy", "pandas", "PIL", "transformers", "jiwer", "rapidfuzz", "psutil",
              "PySide6.QtNetwork", "PySide6.QtQml", "PySide6.QtQuick", "PySide6.QtOpenGL"])
drop = ("opengl32sw", "qt6quick", "qt6qml", "qt6pdf", "qt6virtualkeyboard", "qt6network", "qt6opengl")
a.binaries = [b for b in a.binaries if not Path(b[0]).name.lower().startswith(drop)
              and not b[0].replace("\\", "/").startswith("nvidia/")]
a.datas = [d for d in a.datas if "translations" not in d[0].replace("\\", "/")]
pyz = PYZ(a.pure)
exe = EXE(pyz, a.scripts, exclude_binaries=True, name="Mufarregh", icon="assets/icon.ico", console=False, upx=False,
          version="version_info.txt")
coll = COLLECT(exe, a.binaries, a.datas, name="Mufarregh", upx=False)
