"""محرك التفريغ. يعمل في عملية مستقلة عن الواجهة فلا تتجمد ولا تنهار معه."""
from __future__ import annotations

import ctypes
import os
import sys
import time
import traceback
from pathlib import Path

MODEL_FILES = {  # Systran/faster-whisper-large-v3 @ edaa852ec7e145841d8ffdb056a99866b5f0a478
    "config.json": (2394, "a9306624f5ec14270a014b647e5c316b6e03a662c369758d1b90697a7b0655b9"),
    "preprocessor_config.json": (340, "7ccc62c6f2765af1f3b46c00c9b5894426835a05021c8b9c01eecb6dfb542711"),
    "tokenizer.json": (2480617, "6d8cbd7cd0d8d5815e478dac67b85a26bbe77c1f5e0c6d76d1ce2abc0e5f21ca"),
    "vocabulary.json": (1068114, "c69260f2ab26d659b7c398f9a2b2b48ed0df16c3b47d7326782fd9cba71690c1"),
    "model.bin": (3087284237, "69f74147e3334731bc3a76048724833325d2ec74642fb52620eda87352e3d4f1"),
}
MODEL_URL = "https://huggingface.co/Systran/faster-whisper-large-v3/resolve/edaa852ec7e145841d8ffdb056a99866b5f0a478/"
SR = 16000
CHUNK_S = 600  # تُعالج المقاطع الطويلة على أجزاء تُقص عند الصمت، فتبقى الذاكرة محدودة


class UserError(Exception):
    """خطأ برسالة عربية جاهزة للعرض."""


# ---------------------------------------------------------------- النموذج
def model_ok(d) -> bool:
    try:
        d = Path(d)
        return (d / "model.bin").stat().st_size > 1_000_000 and all(
            (d / n).is_file() for n in ("config.json", "tokenizer.json")) and any(d.glob("vocabulary.*"))
    except OSError:
        return False


def app_dir() -> Path:
    return Path(sys.executable).parent if getattr(sys, "frozen", False) else Path(__file__).resolve().parents[1]


def resolve_model(d) -> Path | None:
    """يقبل مجلد النموذج نفسه أو مجلد HuggingFace الذي يحتويه أو المجلد الأعلى منه."""
    if not d:
        return None
    d = Path(d)
    for pat in ("", "snapshots/*", "*/snapshots/*", "hub/*/snapshots/*", "*"):
        try:
            for c in ([d] if not pat else sorted(d.glob(pat))):
                if model_ok(c):
                    return c
        except OSError:
            pass
    return None


def find_model(saved: str | None) -> Path | None:
    name = "models--Systran--faster-whisper-large-v3"
    for d in (saved, app_dir() / "model", local_dir() / "model",
              Path.home() / ".arabic-studio/models/hf/hub" / name,
              Path.home() / ".cache/huggingface/hub" / name):
        if r := resolve_model(d):
            return r
    return None


def local_dir() -> Path:
    return Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "Mufarregh"


# ---------------------------------------------------------------- العتاد
def _gpu_total_gb() -> float | None:
    try:
        nv = ctypes.WinDLL("nvml.dll")
        if nv.nvmlInit_v2():
            return None
        h = ctypes.c_void_p()
        nv.nvmlDeviceGetHandleByIndex_v2(0, ctypes.byref(h))

        class Mem(ctypes.Structure):
            _fields_ = [("total", ctypes.c_ulonglong), ("free", ctypes.c_ulonglong), ("used", ctypes.c_ulonglong)]

        m = Mem()
        rc = nv.nvmlDeviceGetMemoryInfo(h, ctypes.byref(m))
        nv.nvmlShutdown()
        return None if rc else m.total / 2**30
    except OSError:
        return None


def _add_cuda_dlls() -> None:
    if getattr(sys, "frozen", False):
        dirs = [Path(sys._MEIPASS) / "cuda"]
    else:
        import sysconfig
        dirs = list(Path(sysconfig.get_paths()["purelib"]).glob("nvidia/*/bin"))
    for d in dirs:
        if d.is_dir():
            os.add_dll_directory(str(d))
            os.environ["PATH"] = f"{d}{os.pathsep}{os.environ['PATH']}"


def load_model(path: str, force_cpu: bool):
    """يعيد (النموذج، الجهاز، سبب استخدام المعالج أو None)."""
    import ctranslate2
    import numpy as np
    from faster_whisper import WhisperModel

    reason = "طُلب استخدام المعالج" if force_cpu else None
    if not force_cpu:
        gb = _gpu_total_gb()
        try:
            count = ctranslate2.get_cuda_device_count()
        except Exception:
            count = 0
        if not count:
            reason = "لا يوجد كرت NVIDIA صالح للاستخدام"
        elif gb is not None and gb < 3.5:
            reason = "ذاكرة كرت الشاشة أقل من المطلوب"
        else:
            types = ["float16", "int8_float16"] if gb is None or gb >= 6 else ["int8_float16"]
            for ct in types:
                try:
                    m = WhisperModel(path, device="cuda", compute_type=ct, local_files_only=True)
                    m.detect_language(np.zeros(SR, dtype=np.float32))  # يجبر تحميل مكتبات CUDA الآن
                    return m, "cuda", None
                except Exception:
                    traceback.print_exc()
            reason = "تعذّر تشغيل كرت الشاشة"
    threads = max(1, (os.cpu_count() or 4) // 2)
    return WhisperModel(path, device="cpu", compute_type="int8", cpu_threads=threads, local_files_only=True), "cpu", reason


# ---------------------------------------------------------------- الصوت
def decode(path: str):
    import av
    import av.error
    from faster_whisper.audio import decode_audio

    if not os.path.isfile(path):
        raise UserError("الملف غير موجود. ربما نُقل أو حُذف بعد إضافته.")
    if os.path.getsize(path) == 0:
        raise UserError("الملف فارغ (حجمه صفر).")
    try:
        with av.open(path, metadata_errors="ignore") as c:
            if not c.streams.audio:
                raise UserError("لا يحتوي هذا الملف على صوت.")
            expected = c.duration / av.time_base if c.duration else None
        audio = decode_audio(path, sampling_rate=SR)
    except UserError:
        raise
    except PermissionError:
        raise UserError("لا توجد صلاحية لقراءة الملف، أو أن برنامجًا آخر يستخدمه.")
    except MemoryError:
        raise UserError("الذاكرة لا تكفي لفتح هذا الملف. أغلق بعض البرامج أو قسّم المقطع.")
    except Exception as e:
        traceback.print_exc()
        raise UserError("تعذّرت قراءة الملف. يبدو أنه تالف أو أن صيغته غير مدعومة.") from e
    if len(audio) < SR // 10:
        raise UserError("لم يُعثر على صوت صالح في الملف. قد يكون تالفًا.")
    got = len(audio) / SR
    warn = None
    if expected and expected - got > max(5, expected * 0.05):
        warn = f"الملف تالف جزئيًا: قُرئت {got / 60:.1f} دقيقة من أصل {expected / 60:.1f}."
    return audio, got, warn


def chunks(audio):
    """حدود أجزاء لا تتجاوز CHUNK_S، تُقص عند أهدأ نقطة في آخر 40 ثانية من الجزء."""
    import numpy as np
    n, pos, size, back = len(audio), 0, CHUNK_S * SR, 40 * SR
    while n - pos > size + back:
        lo = pos + size - back
        w = SR * 3 // 10
        x = audio[lo:pos + size]
        e = np.square(x[:len(x) // w * w].reshape(-1, w)).mean(axis=1)
        cut = lo + int(e.argmin()) * w + w // 2
        yield pos, cut
        pos = cut
    yield pos, n


# ---------------------------------------------------------------- التفريغ
# يُمرَّر عبر hotwords لأنها تُحقن في كل نافذة 30 ثانية، أما initial_prompt فيزول أثره بعد الأولى.
MIXED_PROMPT = "افتح الـ laptop وشغّل الـ browser، وبعدين أرسل الـ link في الـ group. Okay, sounds good، وش رايك؟"
VAD = dict(threshold=0.3, min_silence_duration_ms=1000, speech_pad_ms=400)
GHOSTS = ("نانسي قنقر", "اشتركوا في القناة", "لا تنسوا الاشتراك", "amara.org", "thanks for watching",
          "thank you for watching", "sous-titres réalisés", "subtitles by")
TERMS_MAX = 300


def _speech(audio):
    """مواضع الكلام. يُشغَّل VAD على نسخة موحّدة المستوى، لأنه يحذف الكلام الخافت من الصوت الخام."""
    import numpy as np
    from faster_whisper.vad import VadOptions, get_speech_timestamps
    n = SR // 2
    pad = np.pad(audio, (0, -len(audio) % n)).reshape(-1, n)
    rms = np.sqrt(np.square(pad).mean(axis=1))
    k = 7  # أعلى مستوى خلال ±1.5 ثانية، حتى لا تُضخَّم الوقفات بين الكلمات
    env = np.max(np.stack([np.pad(rms, k // 2, mode="edge")[i:i + len(rms)] for i in range(k)]), axis=0)
    gain = np.clip(0.1 / np.maximum(env, 1e-6), 1.0, 60.0)
    at = np.arange(len(audio), dtype=np.float32)
    g = np.interp(at, np.arange(len(gain)) * n + n / 2, gain).astype(np.float32)
    return get_speech_timestamps(np.clip(audio * g, -1, 1), VadOptions(**VAD))


def _has_arabic(model, voiced) -> bool:
    """عينات موزعة على الجزء: هل فيه عربي؟"""
    starts = range(0, max(1, len(voiced) - SR * 5), 30 * SR)
    for st in starts[:: max(1, len(starts) // 8)]:
        _, _, probs = model.detect_language(voiced[st:st + 30 * SR])
        if dict(probs).get("ar", 0) >= 0.10:
            return True
    return False


def options(lang: str, terms: str, has_arabic) -> dict:
    """lang: mixed أو رمز لغة. اختيرت القيم من نتائج المقارنة (docs/comparison.md)."""
    terms = " ".join(terms.split())[:TERMS_MAX]
    if lang == "mixed":
        hot = f"{MIXED_PROMPT} {terms}".strip()
        return dict(language="ar", hotwords=hot) if has_arabic() else dict(multilingual=True, hotwords=hot)
    return dict(language=lang, hotwords=terms or None)


def _ghost(s) -> bool:
    """عبارات يخترعها Whisper عند الموسيقى والصمت. تُحذف فقط إذا شكّ النموذج نفسه بوجود كلام."""
    t = s.text.strip().lower()
    return len(t) < 80 and any(g in t for g in GHOSTS) and (s.no_speech_prob > 0.4 or s.avg_logprob < -0.7)


def transcribe(model, audio, lang: str, terms: str, on_segment, cancelled) -> bool:
    """يستدعي on_segment(start, end, text, done_seconds). يعيد False إذا أُلغي."""
    import numpy as np
    from faster_whisper.vad import SpeechTimestampsMap, collect_chunks
    for a, b in chunks(audio):
        if cancelled():
            return False
        part, off = audio[a:b], a / SR
        speech = _speech(part)
        if speech:
            voiced = np.concatenate(collect_chunks(part, speech)[0])
            clock_map = SpeechTimestampsMap(speech, SR)
            opt = options(lang, terms, lambda: _has_arabic(model, voiced))
            segs, _ = model.transcribe(voiced, task="transcribe", beam_size=5, condition_on_previous_text=False,
                                       vad_filter=False, **opt)
            for s in segs:
                if cancelled():
                    return False
                text = s.text.strip()
                if text and not _ghost(s):
                    st = clock_map.get_original_time(s.start)
                    en = max(st, clock_map.get_original_time(s.end, is_end=True))
                    on_segment(off + st, off + en, text, off + en)
        on_segment(0, 0, "", b / SR)
    return True


# ---------------------------------------------------------------- العملية المستقلة
def worker_main(conn, cancel, model_path: str, force_cpu: bool, log_path: str) -> None:
    """يستقبل (job_id, path, lang, terms) ويرسل رسائل ("نوع", ...)."""
    sys.stdout = sys.stderr = open(log_path, "a", encoding="utf-8", errors="replace", buffering=1)
    os.environ["HF_HUB_OFFLINE"] = "1"
    _add_cuda_dlls()
    try:
        conn.send(("loading",))
        model, device, reason = load_model(model_path, force_cpu)
        conn.send(("ready", device, reason))
    except Exception as e:
        traceback.print_exc()
        low = isinstance(e, MemoryError) or "alloc" in str(e).lower()
        conn.send(("fatal", "الذاكرة لا تكفي لتشغيل النموذج. أغلق بعض البرامج ثم حاول مجددًا." if low else
                   "تعذّر تحميل النموذج. قد تكون ملفاته ناقصة أو تالفة. اختر مجلده أو أعد تحميله من زر «النموذج»."))
        return
    while True:
        try:
            job = conn.recv()
        except EOFError:
            return
        if job is None:
            return
        jid, path, lang, terms = job
        try:
            conn.send(("decoding", jid))
            audio, dur, warn = decode(path)
            conn.send(("started", jid, dur, warn))
            t0 = time.perf_counter()
            for attempt in (0, 1):
                try:
                    done = transcribe(model, audio, lang, terms,
                                      lambda a, b, t, p: conn.send(("segment", jid, a, b, t, p)), cancel.is_set)
                    break
                except RuntimeError:  # نفاد ذاكرة الكرت أو توقف التعريف أثناء العمل
                    traceback.print_exc()
                    if device == "cpu" or attempt:
                        raise
                    del model
                    model, device, reason = load_model(model_path, True)
                    conn.send(("restart", jid))
                    conn.send(("ready", device, "توقف كرت الشاشة أثناء العمل"))
            conn.send(("done", jid, time.perf_counter() - t0) if done else ("cancelled", jid))
        except UserError as e:
            conn.send(("error", jid, str(e)))
        except (BrokenPipeError, EOFError):
            return
        except Exception as e:
            traceback.print_exc()
            conn.send(("error", jid, "الذاكرة لا تكفي لهذا المقطع." if isinstance(e, MemoryError) else
                       "حدث خطأ غير متوقع أثناء التفريغ. التفاصيل في ملف السجل."))


# ---------------------------------------------------------------- تحميل النموذج (بموافقة المستخدم فقط)
def download_model(dest: Path, progress, cancelled) -> None:
    import hashlib
    import shutil
    import urllib.error
    import urllib.request

    base = os.environ.get("MUFARREGH_MODEL_URL") or MODEL_URL
    total = sum(n for n, _ in MODEL_FILES.values())
    try:
        dest.mkdir(parents=True, exist_ok=True)
        if shutil.disk_usage(dest).free < total + 500_000_000:
            raise UserError("المساحة الحرة لا تكفي. يحتاج النموذج إلى نحو 3.5 جيجابايت.")
        before = 0
        for name, (size, sha) in MODEL_FILES.items():
            final, part = dest / name, dest / (name + ".part")
            if not (final.exists() and final.stat().st_size == size):
                have = part.stat().st_size if part.exists() else 0
                if have > size:
                    part.unlink()
                    have = 0
                if have < size:
                    req = urllib.request.Request(base + name, headers={"User-Agent": "python-urllib"})
                    if have:
                        req.add_header("Range", f"bytes={have}-")
                    with urllib.request.urlopen(req, timeout=60) as r:
                        if have and r.status != 206:
                            have = 0
                        with open(part, "ab" if have else "wb") as f:
                            while block := r.read(1 << 20):
                                if cancelled():
                                    return
                                f.write(block)
                                have += len(block)
                                progress(before + have, total)
                h = hashlib.sha256()
                with open(part, "rb") as f:
                    while block := f.read(1 << 22):
                        if cancelled():
                            return
                        h.update(block)
                if h.hexdigest() != sha:
                    if part.stat().st_size >= size:
                        part.unlink()
                    raise UserError("انقطع التحميل أو وصل الملف ناقصًا. اضغط تحميل مرة أخرى ليُستكمل.")
                os.replace(part, final)
            before += size
            progress(before, total)
    except UserError:
        raise
    except urllib.error.URLError as e:
        raise UserError("تعذّر الاتصال. تأكد من الإنترنت ثم اضغط تحميل ليُستكمل من حيث توقف.") from e
    except OSError as e:
        raise UserError("توقف التحميل بسبب انقطاع الاتصال أو تعذّر الكتابة. اضغط تحميل ليُستكمل.") from e
