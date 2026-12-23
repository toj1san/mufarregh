#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod engine;
mod export;
mod models;
mod text;
mod update;

use engine::{Config, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, os::windows::process::CommandExt, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, Mutex}};
use tauri::{AppHandle, Emitter, Manager, State};
use text::{Para, Seg};

const EXTS: [&str; 20] = ["mp3", "wav", "m4a", "ogg", "opus", "flac", "aac", "mp4", "mkv", "mov", "webm", "m4v", "avi", "wma", "wmv", "3gp", "amr", "oga", "mka", "m4b"];

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    theme: String, font: u32, lang: String, terms: String, formats: Vec<String>, stamps: bool, folder: String,
    conflict: String, model: String, model_path: String, accel: String, quality: String, threads: i32,
    open_folder: bool, awake: bool, updates: String,
    /// عُرض اقتراح النموذج السريع على جهاز بلا كرت مناسب
    hint: bool,
    /// الكلمات الإنجليزية: own بحروفها، arabic بحروف عربية حسب لفظها
    letters: String,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { theme: "auto".into(), font: 18, lang: "mixed".into(), terms: String::new(), formats: vec!["docx".into()], stamps: false, folder: String::new(),
            conflict: "ask".into(), model: String::new(), model_path: String::new(), accel: "auto".into(), quality: "auto".into(), threads: 0,
            open_folder: false, awake: true, updates: "auto".into(), hint: false, letters: "own".into() }
    }
}

struct App { dir: PathBuf, set: Mutex<Settings>, eng: Engine, stop_dl: AtomicBool, dl: Mutex<bool>, upd: update::Slot, args: Mutex<Vec<String>> }

impl App {
    fn models(&self) -> PathBuf { self.dir.join("models") }
    fn model(&self) -> Option<PathBuf> {
        let s = self.set.lock().unwrap();
        if s.model == "custom" { let p = PathBuf::from(&s.model_path); return models::valid_file(&p).then_some(p) }
        self.ready(&s.model)
    }
    fn ready(&self, id: &str) -> Option<PathBuf> { models::by_id(id).filter(|m| m.ready(&self.models())).map(|m| m.path(&self.models())) }
    /// النموذج السريع لا يعرف كل اللغات، وWhisper على المعالج أبطأ من أن يكتب أثناء الكلام: يُختار المناسب مما هو موجود.
    fn submit(&self, live: bool, mut job: Value) -> Result<(), String> {
        let mut model = self.model().ok_or("النموذج غير موجود. حمّله من الإعدادات.")?;
        let s = self.set.lock().unwrap().clone();
        let known = models::NANO_LANGS.contains(&s.lang.as_str());
        if s.model == "nano" && !known {
            model = self.ready("large").or(self.ready("turbo")).ok_or("النموذج السريع لا يدعم هذه اللغة. حمّل النموذج الدقيق أو المتوسط من الإعدادات.")?;
        } else if live && known && (s.accel == "cpu" || !strong(self.eng.has_gpu_build())) {
            if let Some(m) = self.ready("nano") { model = m }
        }
        let cfg = Config { model, gpu: s.accel != "cpu", fast: match s.quality.as_str() { "fast" => Some(true), "best" => Some(false), _ => None }, threads: s.threads };
        job["lang"] = json!(s.lang);
        job["terms"] = json!(s.terms);
        job["spell"] = json!(s.letters == "arabic" && matches!(s.lang.as_str(), "mixed" | "ar"));
        self.eng.submit(cfg, job)
    }
}

#[tauri::command]
fn boot(a: State<App>) -> Value {
    json!({ "settings": *a.set.lock().unwrap(), "models": models::list(&a.models()), "modelReady": a.model().is_some(), "exts": EXTS,
        "version": env!("CARGO_PKG_VERSION"), "gpuBuild": a.eng.has_gpu_build(), "cores": std::thread::available_parallelism().map_or(4, |n| n.get()),
        "ram": ram_gb(), "strong": strong(a.eng.has_gpu_build()), "nanoLangs": models::NANO_LANGS, "dataDir": a.dir, "args": std::mem::take(&mut *a.args.lock().unwrap()) })
}

#[tauri::command]
fn save_settings(a: State<App>, settings: Settings) -> Result<Value, String> {
    let data = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    *a.set.lock().unwrap() = settings;
    fs::create_dir_all(&a.dir).and_then(|_| fs::write(a.dir.join("settings.tmp"), data))
        .and_then(|_| fs::rename(a.dir.join("settings.tmp"), a.dir.join("settings.json"))).map_err(|_| "تعذّر حفظ الإعدادات.".to_string())?;
    Ok(json!({ "modelReady": a.model().is_some() }))
}

/// يفرز المسارات: المجلد يُستبدل بما فيه من مقاطع، وغير المدعوم يُعاد منفصلًا.
#[tauri::command]
fn expand(paths: Vec<String>) -> Value {
    let ok = |p: &Path| p.extension().is_some_and(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()));
    let (mut good, mut bad) = (vec![], vec![]);
    for p in paths.iter().map(PathBuf::from) {
        if p.is_dir() {
            let mut v: Vec<_> = fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).filter(|x| x.is_file() && ok(x)).collect();
            v.sort();
            good.extend(v);
        } else if ok(&p) { good.push(p) } else { bad.push(p.file_name().unwrap_or_default().to_string_lossy().to_string()) }
    }
    let files: Vec<Value> = good.iter().map(|p| json!({ "path": p, "name": p.file_name().unwrap_or_default().to_string_lossy() })).collect();
    json!({ "files": files, "bad": bad })
}

#[tauri::command]
fn transcribe(a: State<App>, id: u64, path: String) -> Result<(), String> {
    a.submit(false, json!({ "cmd": "job", "id": id, "path": path }))
}

/// مكان التسجيل القادم: مجلد الحفظ المختار، أو مجلد باسم التطبيق في المستندات.
#[tauri::command]
fn new_recording(app: AppHandle, a: State<App>) -> Result<Value, String> {
    let f = a.set.lock().unwrap().folder.clone();
    let dir = if f.is_empty() { app.path().document_dir().map_err(|_| "تعذّر الوصول إلى مجلد المستندات. اختر مجلد حفظ من الإعدادات.")?.join("Mufarregh") } else { PathBuf::from(f) };
    fs::create_dir_all(&dir).map_err(|_| "تعذّر فتح مجلد الحفظ. اختر مجلدًا آخر من الإعدادات.")?;
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let name = format!("تسجيل {}-{:02}-{:02} {:02}.{:02}.{:02}.wav", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    Ok(json!({ "path": dir.join(&name), "name": name }))
}
#[tauri::command]
fn record(a: State<App>, id: u64, path: String) -> Result<(), String> { a.submit(true, json!({ "cmd": "live", "id": id, "path": path })) }
#[tauri::command]
fn finish(a: State<App>) { a.eng.finish() }
#[tauri::command]
fn cancel(a: State<App>) { a.eng.cancel() }

#[tauri::command]
fn layout(segs: Vec<Seg>, text: Option<String>) -> Vec<Para> {
    match text { Some(t) => text::retime(&segs, &t).0, None => text::paragraphs(&segs) }
}

#[tauri::command]
fn existing(a: State<App>, paths: Vec<String>) -> Vec<PathBuf> {
    let s = a.set.lock().unwrap();
    let f = (!s.folder.is_empty()).then(|| PathBuf::from(&s.folder));
    paths.iter().flat_map(|p| s.formats.iter().map(|x| export::target(Path::new(p), f.as_deref(), x)).collect::<Vec<_>>()).filter(|p| p.exists()).collect()
}

#[derive(Deserialize)]
struct SaveReq { path: String, duration: f64, segs: Vec<Seg>, text: Option<String>, overwrite: Vec<PathBuf> }

#[tauri::command(async)]
fn save(a: State<App>, req: SaveReq) -> Result<Value, String> {
    let s = a.set.lock().unwrap().clone();
    let src = Path::new(&req.path);
    let folder = (!s.folder.is_empty()).then(|| PathBuf::from(&s.folder));
    let (paras, segs) = match &req.text { Some(t) => text::retime(&req.segs, t), None => (text::paragraphs(&req.segs), req.segs.clone()) };
    let title = src.file_stem().unwrap_or_default().to_string_lossy();
    let (mut saved, mut locked) = (vec![], false);
    for f in &s.formats {
        let bom = |t: String| [b"\xef\xbb\xbf", t.as_bytes()].concat(); // لتفتح العربية صحيحة في كل البرامج
        let data = match f.as_str() {
            "docx" => export::docx(&title, req.duration, &paras, s.stamps).map_err(|e| e.to_string())?,
            "txt" => bom(export::txt(&paras, s.stamps)),
            "srt" => bom(export::srt(&segs)),
            _ => continue,
        };
        let t = export::target(src, folder.as_deref(), f);
        let over = req.overwrite.contains(&t);
        let mut r = export::write(&t, &data, over);
        if over && r.is_err() { r = export::write(&t, &data, false); locked = r.is_ok() } // مفتوح في Word مثلًا
        saved.push(r.map_err(|e| match e.raw_os_error() {
            Some(112) | Some(39) => "القرص ممتلئ. وفّر مساحة ثم اضغط حفظ.",
            Some(5) | Some(19) => "لا توجد صلاحية للحفظ في هذا المجلد. اختر مجلدًا آخر ثم اضغط حفظ.",
            Some(3) => "مجلد الحفظ لم يعد موجودًا. اختر مجلدًا آخر ثم اضغط حفظ.",
            _ => "تعذّر الحفظ. اختر مجلدًا آخر ثم اضغط حفظ.",
        })?);
    }
    Ok(json!({ "saved": saved, "locked": locked }))
}

#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let mut c = std::process::Command::new("explorer.exe");
    if p.is_file() { c.raw_arg(format!("/select,\"{path}\"")); } else if p.is_dir() { c.arg(&p); } else { return Err("لم يعد هذا المكان موجودًا.".into()) }
    c.spawn().map(|_| ()).map_err(|_| "تعذّر فتح المجلد.".into())
}

#[tauri::command]
fn check_model_file(path: String) -> bool { models::valid_file(Path::new(&path)) }
#[tauri::command]
fn list_models(a: State<App>) -> Vec<models::Info> { models::list(&a.models()) }
#[tauri::command]
fn stop_download(a: State<App>) { a.stop_dl.store(true, Ordering::Relaxed) }
#[tauri::command]
fn delete_model(a: State<App>, id: String) -> Result<(), String> {
    if a.eng.busy() { return Err("انتظر انتهاء التحويل أولًا.".into()) }
    a.eng.stop();
    models::remove(models::by_id(&id).ok_or("نموذج غير معروف")?, &a.models())
}
#[tauri::command]
fn download_model(app: AppHandle, a: State<App>, id: String) -> Result<(), String> {
    let m = models::by_id(&id).ok_or("نموذج غير معروف")?;
    let mut on = a.dl.lock().unwrap();
    if *on { return Err("يوجد تحميل جارٍ.".into()) }
    *on = true;
    a.stop_dl.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        let a = app.state::<App>();
        let r = models::download(m, &a.models(), &a.stop_dl, |x, t| { let _ = app.emit("download", json!({ "id": m.id, "have": x, "total": t })); });
        *a.dl.lock().unwrap() = false;
        let _ = app.emit("download", json!({ "id": m.id, "end": true, "ok": r == Ok(true), "error": r.err() }));
    });
    Ok(())
}

/// يمنع سكون الجهاز أثناء التحويل الطويل.
#[tauri::command]
fn awake(on: bool) {
    use windows::Win32::System::Power::*;
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
}
#[tauri::command]
fn quit(app: AppHandle, a: State<App>) { a.eng.stop(); app.exit(0) }

fn ram_gb() -> u64 {
    use windows::Win32::System::SystemInformation::*;
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map_or(8, |_| (m.ullTotalPhys as f64 / 1_073_741_824.0).round() as u64)
}

/// كرت شاشة مستقل بذاكرة تكفي النموذج الدقيق؟ الكروت المدمجة في أغلب اللابتوبات لا تكفي.
fn strong(gpu_build: bool) -> bool {
    use windows::Win32::Graphics::Dxgi::*;
    static VRAM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let v = *VRAM.get_or_init(|| unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return 0 };
        (0..).map_while(|i| f.EnumAdapters1(i).ok()).filter_map(|a| a.GetDesc1().ok()).map(|d| d.DedicatedVideoMemory).max().unwrap_or(0)
    });
    gpu_build && v >= 3_500_000_000 && std::env::var_os("MUFARREGH_WEAK").is_none()
}

fn files_from(args: impl Iterator<Item = String>) -> Vec<String> { args.skip(1).filter(|a| Path::new(a).exists()).collect() }

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            let _ = app.emit("open-files", files_from(args.into_iter()));
            if let Some(w) = app.get_webview_window("main") { let _ = w.unminimize(); let _ = w.set_focus(); }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            fs::create_dir_all(&dir)?;
            let log = dir.join("engine.log");
            if fs::metadata(&log).is_ok_and(|m| m.len() > 1_000_000) { let _ = fs::remove_file(&log); }
            let mut old: Value = fs::read_to_string(dir.join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            // الإصدار 2.0 كان يحفظ "best" افتراضيًا، والآن يختار التطبيق حسب الجهاز
            if old.is_object() && old.get("updates").is_none() && old["quality"] == "best" { old["quality"] = json!("auto") }
            let set = serde_json::from_value(old).unwrap_or_default();
            let res = app.path().resource_dir()?.join("resources");
            let res = PathBuf::from(res.to_string_lossy().trim_start_matches(r"\\?\"));
            app.manage(App { eng: Engine::new(app.handle().clone(), res, log), dir, set: Mutex::new(set), stop_dl: Default::default(), dl: Default::default(), upd: Default::default(), args: Mutex::new(files_from(std::env::args())) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![boot, save_settings, expand, transcribe, new_recording, record, finish, cancel, layout, existing, save, reveal, check_model_file, list_models, stop_download, delete_model, download_model, awake, quit, update::check_update, update::install_update])
        .run(tauri::generate_context!())
        .expect("تعذّر تشغيل التطبيق");
}
