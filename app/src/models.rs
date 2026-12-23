//! النماذج المتاحة: مكانها، وتحميلها (باستكمال وتحقق من البصمة)، وحذفها.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{fs::{self, File}, io::{Read, Seek, Write}, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};

pub struct Model { pub id: &'static str, base: &'static str, pub file: &'static str, pub size: u64, pub sha: &'static str }

const WHISPER: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
const NANO: &str = "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/";
/// لغات النموذج السريع. ما عداها يحتاج أحد نموذجي Whisper.
pub const NANO_LANGS: [&str; 15] = ["mixed", "ar", "en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi"];
pub const MODELS: [Model; 3] = [
    Model { id: "nano", base: NANO, file: "cohere-transcribe-2.0-nano-Q8_0.gguf", size: 527797280, sha: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89" },
    Model { id: "turbo", base: WHISPER, file: "ggml-large-v3-turbo-q5_0.bin", size: 574041195, sha: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2" },
    Model { id: "large", base: WHISPER, file: "ggml-large-v3-q5_0.bin", size: 1081140203, sha: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1" },
];

pub fn by_id(id: &str) -> Option<&'static Model> { MODELS.iter().find(|m| m.id == id) }

impl Model {
    pub fn path(&self, dir: &Path) -> PathBuf { dir.join(self.file) }
    pub fn ready(&self, dir: &Path) -> bool { fs::metadata(self.path(dir)).is_ok_and(|m| m.len() == self.size) }
    fn part(&self, dir: &Path) -> PathBuf { dir.join(format!("{}.part", self.file)) }
}

/// ملف بصيغة whisper.cpp؟ (العلامة السحرية ggml)
pub fn valid_file(p: &Path) -> bool {
    let mut b = [0u8; 4];
    File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b == b"lmgg" && fs::metadata(p).is_ok_and(|m| m.len() > 20_000_000)
}

#[derive(Serialize, Clone)]
pub struct Info { pub id: &'static str, pub size: u64, pub ready: bool, pub partial: u64 }

pub fn list(dir: &Path) -> Vec<Info> {
    MODELS.iter().map(|m| Info { id: m.id, size: m.size, ready: m.ready(dir), partial: fs::metadata(m.part(dir)).map_or(0, |x| x.len()) }).collect()
}

pub fn remove(m: &Model, dir: &Path) -> Result<(), String> {
    for p in [m.path(dir), m.part(dir)] {
        if p.exists() { fs::remove_file(p).map_err(|_| "تعذّر حذف النموذج. قد يكون مستخدمًا الآن.".to_string())? }
    }
    Ok(())
}

fn free_space(dir: &Path) -> u64 {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let mut n = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut n), None, None) }.map_or(u64::MAX, |_| n)
}

pub fn download(m: &Model, dir: &Path, stop: &AtomicBool, mut progress: impl FnMut(u64, u64)) -> Result<bool, String> {
    const NET: &str = "انقطع الاتصال. تأكد من الإنترنت ثم اضغط تحميل ليُستكمل من حيث توقف.";
    const DISK: &str = "تعذّرت الكتابة على القرص. تأكد من المساحة الحرة ثم حاول مجددًا.";
    fs::create_dir_all(dir).map_err(|_| DISK)?;
    let part = m.part(dir);
    let mut f = File::options().create(true).read(true).append(true).open(&part).map_err(|_| DISK)?;
    let mut have = f.metadata().map_err(|_| DISK)?.len();
    if have > m.size { f.set_len(0).map_err(|_| DISK)?; have = 0 }
    if free_space(dir) < m.size - have + 200_000_000 {
        return Err(format!("المساحة الحرة لا تكفي. يلزم نحو {:.1} جيجابايت.", (m.size - have) as f64 / 1e9 + 0.2));
    }
    let base = std::env::var("MUFARREGH_MODEL_URL").unwrap_or_else(|_| m.base.into());
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(tls).timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30))).build().into();
    let (mut tries, mut tick) = (0, Instant::now());
    while have < m.size {
        if stop.load(Ordering::Relaxed) { return Ok(false) }
        let before = have;
        let r = agent.get(format!("{base}{}", m.file)).header("Range", format!("bytes={have}-")).call();
        if let Ok(r) = r {
            if have > 0 && r.status() != 206 { f.set_len(0).map_err(|_| DISK)?; have = 0 }
            let mut rd = r.into_body().into_reader();
            let mut buf = vec![0u8; 1 << 18];
            while let Ok(n) = rd.read(&mut buf) {
                if n == 0 { break }
                if stop.load(Ordering::Relaxed) { return Ok(false) }
                f.write_all(&buf[..n]).map_err(|_| DISK)?;
                have += n as u64;
                if tick.elapsed().as_millis() > 200 { tick = Instant::now(); progress(have, m.size) }
            }
        }
        if have < m.size { // إعادة المحاولة تلقائيًا، ويُصفَّر العداد كلما تقدم التحميل
            tries = if have > before { 0 } else { tries + 1 };
            if tries >= 3 { return Err(NET.into()) }
            std::thread::sleep(Duration::from_secs(1 + tries));
        }
    }
    progress(m.size, m.size);
    f.rewind().map_err(|_| DISK)?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(|_| DISK)?;
        if n == 0 { break }
        h.update(&buf[..n]);
    }
    drop(f);
    if h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() != m.sha {
        let _ = fs::remove_file(&part);
        return Err("وصل الملف تالفًا فحُذف. اضغط تحميل مرة أخرى.".into());
    }
    fs::rename(&part, m.path(dir)).map_err(|_| DISK)?;
    Ok(true)
}
