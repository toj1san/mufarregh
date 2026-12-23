//! تشغيل عملية التفريغ ومراقبتها: كرت الشاشة ثم المعالج، وإلغاء مضمون، وتعافٍ من الانهيار.
use serde_json::{json, Value};
use std::{fs::File, io::{BufRead, BufReader, Write}, os::windows::process::CommandExt, path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio}, sync::{Arc, Mutex}, time::Duration};
use tauri::{AppHandle, Emitter};

#[derive(Clone, PartialEq)]
pub struct Config { pub model: PathBuf, pub gpu: bool, pub fast: Option<bool>, pub threads: i32 }

struct Proc { child: Child, stdin: ChildStdin, cfg: Config, kind: usize }

#[derive(Default)]
struct State { proc: Option<Proc>, gen: u64, job: Option<Value>, cancelled: bool, jobs: u64, skip_gpu: bool, note: Option<String>, mic: bool }

#[derive(Clone)]
pub struct Engine { st: Arc<Mutex<State>>, dir: PathBuf, log: PathBuf, app: AppHandle }

/// بالترتيب: كرت الشاشة (Vulkan)، ثم معالج حديث، ثم معالج قديم بلا AVX2
const EXES: [&str; 3] = ["mufarregh-engine-gpu.exe", "mufarregh-engine.exe", "mufarregh-engine-compat.exe"];

const CUT: &str = "توقفت الكتابة فجأة، لكن التسجيل محفوظ حتى تلك اللحظة. اضغط تحويل لكتابته.";

impl Engine {
    pub fn new(app: AppHandle, dir: PathBuf, log: PathBuf) -> Self { Engine { st: Default::default(), dir, log, app } }

    fn send(&self, v: Value) { let _ = self.app.emit("engine", v); }
    pub fn has_gpu_build(&self) -> bool { self.dir.join(EXES[0]).exists() }

    fn pick(&self, cfg: &Config, skip_gpu: bool) -> usize {
        let nano = cfg.model.extension().is_some_and(|e| e == "gguf"); // النموذج السريع مصمم للمعالج
        if cfg.gpu && !nano && !skip_gpu && self.has_gpu_build() && vulkan() { return 0 }
        let modern = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2");
        if modern { 1 } else { 2 }
    }

    pub fn submit(&self, cfg: Config, job: Value) -> Result<(), String> {
        let mut s = self.st.lock().unwrap();
        s.cancelled = false;
        s.mic = false;
        s.jobs += 1;
        s.job = Some(job.clone());
        if s.proc.as_ref().is_some_and(|p| p.cfg != cfg) { kill(&mut s); s.skip_gpu = false; s.note = None }
        if s.proc.is_none() { self.spawn(&mut s, cfg)? }
        let ok = s.proc.as_mut().is_some_and(|p| writeln!(p.stdin, "{job}").and_then(|_| p.stdin.flush()).is_ok());
        if !ok { eprintln!("submit: العملية أُغلقت، وسيعالجها المراقب") }
        Ok(())
    }

    fn spawn(&self, s: &mut State, cfg: Config) -> Result<(), String> {
        let kind = self.pick(&cfg, s.skip_gpu);
        let err = || File::options().create(true).append(true).open(&self.log).map_or(Stdio::null(), Stdio::from);
        const MISSING: &str = "ملفات محرك التفريغ ناقصة. أعد تثبيت التطبيق.";
        let mut child = Command::new(self.dir.join(EXES[kind])).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(err())
            .creation_flags(0x0800_0000 | 0x0000_4000) // بلا نافذة، وبأولوية أقل من المعتاد حتى يبقى الجهاز سلسًا
            .spawn().map_err(|_| MISSING.to_string())?;
        let mut stdin = child.stdin.take().ok_or(MISSING)?;
        let out = child.stdout.take().ok_or(MISSING)?;
        let load = json!({"cmd":"load","model":cfg.model,"vad":self.dir.join("silero-vad.ggml"),"gpu":kind == 0,"threads":cfg.threads,"fast":cfg.fast.unwrap_or(kind != 0)});
        let _ = writeln!(stdin, "{load}");
        s.gen += 1;
        let gen = s.gen;
        s.proc = Some(Proc { child, stdin, cfg, kind });
        self.send(json!({"ev":"loading"}));
        let me = self.clone();
        std::thread::spawn(move || me.watch(gen, out));
        Ok(())
    }

    fn watch(&self, gen: u64, out: std::process::ChildStdout) {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let Ok(mut v) = serde_json::from_str::<Value>(&line) else { continue };
            let mut s = self.st.lock().unwrap();
            if s.gen != gen { return }
            let gpu = s.proc.as_ref().is_some_and(|p| p.kind == 0);
            match v["ev"].as_str().unwrap_or("") {
                "mic" => s.mic = true,
                "ready" => { v["note"] = json!(s.note.clone()) }
                "fatal" | "failed" if gpu => return self.fallback(&mut s),
                "fatal" => { kill(&mut s); s.job = None }
                "done" | "error" | "cancelled" => { s.job = None; self.rest(s.gen, s.jobs) }
                "failed" => { s.job = None; v["ev"] = json!("error") }
                _ => {}
            }
            drop(s);
            self.send(v);
        }
        // أُغلق المخرج: إما أنهيناها نحن (تغيّر gen) أو انهارت
        let mut s = self.st.lock().unwrap();
        if s.gen != gen { return }
        let gpu = s.proc.as_ref().is_some_and(|p| p.kind == 0);
        if gpu && s.job.is_some() && !s.cancelled { return self.fallback(&mut s) }
        kill(&mut s);
        if let Some(j) = s.job.take() {
            let (c, mic) = (s.cancelled, s.mic);
            drop(s);
            self.send(if c { json!({"ev":"cancelled","id":j["id"]}) } else {
                json!({"ev":"error","id":j["id"],"msg":if mic { CUT } else { "توقف محرك التفريغ فجأة، وغالبًا لأن ذاكرة الجهاز لا تكفي. أغلق بعض البرامج أو جرّب النموذج السريع." }}) });
        }
    }

    fn fallback(&self, s: &mut State) {
        let Some(cfg) = s.proc.as_ref().map(|p| p.cfg.clone()) else { return };
        kill(s);
        s.skip_gpu = true;
        s.note = Some("تعذّر استخدام كرت الشاشة".into());
        let Some(j) = s.job.clone() else { return };
        if s.mic { s.job = None; return self.send(json!({"ev":"error","id":j["id"],"msg":CUT})) } // لا يُعاد تسجيل بدأ
        self.send(json!({"ev":"restart","id":j["id"]}));
        match self.spawn(s, cfg) {
            Ok(()) => { if let Some(p) = s.proc.as_mut() { let _ = writeln!(p.stdin, "{j}"); } }
            Err(m) => { s.job = None; self.send(json!({"ev":"error","id":j["id"],"msg":m})) }
        }
    }

    /// ينهي التسجيل المباشر. يكتب المحرك ما بقي ثم يرسل done.
    pub fn finish(&self) {
        if let Some(p) = self.st.lock().unwrap().proc.as_mut() { let _ = writeln!(p.stdin, "{{\"cmd\":\"stop\"}}"); }
    }

    /// يطلب التوقف، وإن لم يستجب المحرك خلال ثانيتين تُنهى عمليته.
    pub fn cancel(&self) {
        let gen = {
            let mut s = self.st.lock().unwrap();
            if s.job.is_none() { return }
            s.cancelled = true;
            if let Some(p) = s.proc.as_mut() { let _ = writeln!(p.stdin, "{{\"cmd\":\"cancel\"}}"); }
            s.gen
        };
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let mut s = me.st.lock().unwrap();
            if s.gen == gen && s.cancelled {
                if let Some(j) = s.job.take() { kill(&mut s); drop(s); me.send(json!({"ev":"cancelled","id":j["id"]})) }
            }
        });
    }

    /// يحرر ذاكرة النموذج (1 إلى 2 جيجابايت) إذا بقي التطبيق دون عمل خمس دقائق.
    fn rest(&self, gen: u64, jobs: u64) {
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(300));
            let mut s = me.st.lock().unwrap();
            if s.gen == gen && s.jobs == jobs && s.job.is_none() { kill(&mut s) }
        });
    }

    pub fn busy(&self) -> bool { self.st.lock().unwrap().job.is_some() }
    pub fn stop(&self) { let mut s = self.st.lock().unwrap(); s.job = None; s.skip_gpu = false; s.note = None; kill(&mut s) }
}

fn kill(s: &mut State) {
    s.gen += 1;
    if let Some(mut p) = s.proc.take() { let _ = p.child.kill(); let _ = p.child.wait(); }
}

/// مكتبة Vulkan تأتي مع تعريف كرت الشاشة. غيابها يعني ألا كرت صالحًا.
fn vulkan() -> bool {
    Path::new(&std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\vulkan-1.dll").exists()
}
