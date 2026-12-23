//! التسجيل من الميكروفون: يكتب ملف WAV أولًا بأول، ويسلّم الصوت للتفريغ المباشر (16 كيلوهرتز، قناة واحدة).
use crate::audio::SR;
use std::{collections::VecDeque, fs::File, io::{Seek, SeekFrom, Write}, path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex}, time::Duration};

const NO_MIC: &str = "لم يُعثر على ميكروفون. وصّل ميكروفونًا ثم حاول مجددًا.";
const DENIED: &str = "ويندوز يمنع استخدام الميكروفون. افتح إعدادات ويندوز، ثم الخصوصية والأمان، ثم الميكروفون، واسمح لتطبيقات سطح المكتب باستخدامه.";
const BUSY: &str = "تعذّر تشغيل الميكروفون. قد يكون برنامج آخر يستخدمه وحده.";
const DISK: &str = "تعذّر حفظ التسجيل. تأكد من مساحة القرص ومن مجلد الحفظ.";
const LOST: &str = "انقطع الميكروفون، فتوقف التسجيل عند تلك اللحظة";

#[derive(Default)]
struct Buf { a: VecDeque<f32>, off: usize }

pub struct Mic { buf: Arc<Mutex<Buf>>, ended: Arc<AtomicBool>, warn: Arc<Mutex<Option<&'static str>>>, th: Option<std::thread::JoinHandle<()>> }

struct Wav { f: File, n: u32 }
impl Wav {
    fn new(p: &Path) -> std::io::Result<Self> { let mut w = Wav { f: File::create_new(p)?, n: 0 }; w.head()?; Ok(w) }
    /// يُحدَّث الرأس كل ثانية ليبقى الملف صالحًا لو انقطع التيار أو انهار البرنامج.
    fn head(&mut self) -> std::io::Result<()> {
        let (mut h, sr) = (Vec::with_capacity(44), SR as u32);
        h.extend(b"RIFF"); h.extend((36 + self.n).to_le_bytes()); h.extend(b"WAVEfmt "); h.extend(16u32.to_le_bytes());
        h.extend([1, 0, 1, 0]); h.extend(sr.to_le_bytes()); h.extend((sr * 2).to_le_bytes()); h.extend([2, 0, 16, 0]);
        h.extend(b"data"); h.extend(self.n.to_le_bytes());
        self.f.seek(SeekFrom::Start(0))?; self.f.write_all(&h)?; self.f.seek(SeekFrom::End(0)).map(|_| ())
    }
    fn put(&mut self, x: &[f32]) -> std::io::Result<()> {
        let b: Vec<u8> = x.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
        self.n = self.n.saturating_add(b.len() as u32);
        self.f.write_all(&b)
    }
}

impl Mic {
    /// `tick(ثوانٍ، مستوى الصوت 0..1)` نحو خمس مرات في الثانية. يعيد المسجّل واسم الميكروفون.
    pub fn start(wav: PathBuf, stop: Arc<AtomicBool>, mut tick: impl FnMut(f64, f32) + Send + 'static) -> Result<(Self, String), String> {
        let (buf, ended, warn) = (Arc::new(Mutex::new(Buf::default())), Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let (b, e, w) = (buf.clone(), ended.clone(), warn.clone());
        let th = std::thread::spawn(move || {
            let mut run = || -> Result<(), String> {
                let mut src = source()?;
                let mut out = Wav::new(&wav).map_err(|_| DISK.to_string())?;
                let _ = tx.send(Ok(src.name()));
                let (mut n, mut mark, mut peak) = (0usize, 0usize, 0f32);
                loop {
                    let last = stop.load(Ordering::Relaxed);
                    let x = match src.read() { Ok(x) => x, Err(_) => { *w.lock().unwrap() = Some(LOST); break } };
                    if !x.is_empty() {
                        if out.put(&x).is_err() { *w.lock().unwrap() = Some("امتلأ القرص أو تعذّرت الكتابة، فتوقف التسجيل"); break }
                        peak = x.iter().fold(peak, |m, v| m.max(v.abs()));
                        n += x.len();
                        b.lock().unwrap().a.extend(x);
                        if n / SR > mark / SR { let _ = out.head(); }
                        if n - mark >= SR / 5 { tick(n as f64 / SR as f64, peak); mark = n; peak = 0.0 }
                    }
                    if last { break }
                    std::thread::sleep(Duration::from_millis(15));
                }
                let _ = out.head();
                Ok(())
            };
            if let Err(m) = run() { let _ = tx.send(Err(m)); }
            e.store(true, Ordering::Release);
        });
        let name = rx.recv().map_err(|_| BUSY.to_string())??;
        Ok((Mic { buf, ended, warn, th: Some(th) }, name))
    }
    /// الصوت من الموضع `from` حتى الآن. ما قبله يُحذف من الذاكرة.
    pub fn since(&self, from: usize) -> Vec<f32> {
        let mut b = self.buf.lock().unwrap();
        let n = from.saturating_sub(b.off).min(b.a.len());
        b.a.drain(..n); b.off += n;
        b.a.iter().copied().collect()
    }
    pub fn len(&self) -> usize { let b = self.buf.lock().unwrap(); b.off + b.a.len() }
    pub fn ended(&self) -> bool { self.ended.load(Ordering::Acquire) }
    pub fn warn(&self) -> Option<&'static str> { *self.warn.lock().unwrap() }
    pub fn join(&mut self) { if let Some(t) = self.th.take() { let _ = t.join(); } }
}

trait Source { fn name(&self) -> String; fn read(&mut self) -> Result<Vec<f32>, ()>; }

fn source() -> Result<Box<dyn Source>, String> {
    // للاختبار: ملف يُقرأ بسرعته الطبيعية كأنه ميكروفون
    if let Some(p) = std::env::var_os("MUFARREGH_MIC_FILE") {
        return Ok(Box::new(Fake { a: crate::audio::decode(Path::new(&p))?.pcm, i: 0, t: std::time::Instant::now() }));
    }
    wasapi::Wasapi::open().map(|w| Box::new(w) as Box<dyn Source>).map_err(|e| {
        eprintln!("mic: {e:?}");
        match e.code().0 as u32 { 0x80070490 => NO_MIC, 0x80070005 => DENIED, _ => BUSY }.into()
    })
}

struct Fake { a: Vec<f32>, i: usize, t: std::time::Instant }
impl Source for Fake {
    fn name(&self) -> String { "ملف اختبار".into() }
    fn read(&mut self) -> Result<Vec<f32>, ()> {
        let to = (self.t.elapsed().as_secs_f64() * SR as f64) as usize;
        let v = (self.i..to).map(|k| self.a.get(k).copied().unwrap_or(0.0)).collect();
        self.i = to.max(self.i);
        Ok(v)
    }
}

mod wasapi {
    use super::SR;
    use windows::{core::Result, Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Media::Audio::*, System::Com::*}};

    pub struct Wasapi { cl: IAudioClient, cap: IAudioCaptureClient, name: String }
    impl Wasapi {
        pub fn open() -> Result<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let dev = en.GetDefaultAudioEndpoint(eCapture, eConsole)?;
                let name = dev.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default();
                let cl: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
                let sr = SR as u32;
                // 3 = أرقام عشرية. ويندوز يحوّل المعدل والقنوات بنفسه
                let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: sr, nAvgBytesPerSec: sr * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
                cl.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 20_000_000, 0, &f, None)?;
                let cap: IAudioCaptureClient = cl.GetService()?;
                cl.Start()?;
                Ok(Wasapi { cl, cap, name })
            }
        }
    }
    impl super::Source for Wasapi {
        fn name(&self) -> String { self.name.clone() }
        fn read(&mut self) -> std::result::Result<Vec<f32>, ()> {
            let mut v = vec![];
            unsafe {
                while self.cap.GetNextPacketSize().map_err(|e| eprintln!("mic: {e:?}"))? > 0 {
                    let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0u32, 0u32);
                    self.cap.GetBuffer(&mut p, &mut n, &mut fl, None, None).map_err(|e| eprintln!("mic: {e:?}"))?;
                    if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { v.resize(v.len() + n as usize, 0.0) }
                    else { v.extend_from_slice(std::slice::from_raw_parts(p as *const f32, n as usize)) }
                    self.cap.ReleaseBuffer(n).map_err(|_| ())?;
                }
            }
            Ok(v)
        }
    }
    impl Drop for Wasapi { fn drop(&mut self) { unsafe { let _ = self.cl.Stop(); } } }
}
