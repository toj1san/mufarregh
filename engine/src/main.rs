//! عملية التفريغ المستقلة: أوامر JSON سطرًا سطرًا على stdin، وأحداث على stdout.
//! انفصالها عن الواجهة يعني أن أي انهيار في تعريف كرت الشاشة لا يغلق التطبيق.
mod asr;
mod audio;
mod mic;
mod nano;
mod spell;
#[cfg(windows)]
mod mf;

use serde::Deserialize;
use serde_json::json;
use std::{io::{BufRead, Write}, path::Path, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc}, time::Instant};

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Cmd {
    Load { model: String, vad: String, #[serde(default)] gpu: bool, #[serde(default)] threads: i32, #[serde(default)] fast: bool },
    Job { id: u64, path: String, lang: String, #[serde(default)] terms: String, #[serde(default)] spell: bool },
    /// تسجيل مباشر من الميكروفون إلى الملف `path`، ينهيه Stop
    Live { id: u64, path: String, lang: String, #[serde(default)] terms: String, #[serde(default)] spell: bool },
    Stop,
    Cancel,
}

fn emit(v: serde_json::Value) {
    let mut o = std::io::stdout().lock();
    if writeln!(o, "{v}").and_then(|_| o.flush()).is_err() {
        std::process::exit(0); // أُغلقت الواجهة
    }
}

#[cfg(feature = "gpu")]
fn device() -> Option<String> { whisper_rs::vulkan::list_devices().first().map(|d| d.name.clone()) }
#[cfg(not(feature = "gpu"))]
fn device() -> Option<String> { None }

/// يمنع ويندوز 11 من تهدئة العملية (EcoQoS) لأنها بلا نافذة، وإلا بطؤ التفريغ كثيرًا على اللابتوبات.
fn full_speed() {
    use windows::Win32::System::Threading::*;
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED, StateMask: 0 };
    let _ = unsafe { SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s as *const _ as *const _, std::mem::size_of_val(&s) as u32) };
}

fn main() {
    full_speed();
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Cmd>();
    let stop = Arc::new(AtomicBool::new(false));
    let (c, st) = (cancel.clone(), stop.clone());
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str::<Cmd>(line.trim_start_matches('\u{feff}')) {
                Ok(Cmd::Cancel) => { c.store(true, Ordering::Relaxed); st.store(true, Ordering::Relaxed) }
                Ok(Cmd::Stop) => st.store(true, Ordering::Relaxed),
                Ok(m) => {
                    if matches!(m, Cmd::Job { .. } | Cmd::Live { .. }) { c.store(false, Ordering::Relaxed); st.store(false, Ordering::Relaxed) }
                    if tx.send(m).is_err() { break }
                }
                Err(e) => eprintln!("أمر غير مفهوم: {e}"),
            }
        }
        if std::env::var_os("MUFARREGH_KEEP").is_none() { std::process::exit(0) } // انتهت الواجهة
    });
    let mut asr: Option<asr::Asr> = None;
    for m in rx {
        match m {
            Cmd::Load { model, vad, gpu, threads, fast } => {
                let threads = if threads > 0 { threads } else { num_cpus::get_physical().clamp(1, 12) as i32 };
                let gpu = gpu && cfg!(feature = "gpu");
                asr = None;
                let device = if gpu { device() } else { None };
                if gpu && device.is_none() { // يتولى التطبيق الانتقال إلى المعالج مع تنبيه
                    eprintln!("load: no usable gpu");
                    emit(json!({"ev":"fatal","msg":"لا يوجد كرت شاشة مناسب."}));
                    continue;
                }
                let q = if fast { asr::Quality::Fast } else { asr::Quality::Best };
                match asr::Asr::load(&model, &vad, gpu, threads, q) {
                    Ok(a) => { asr = Some(a); emit(json!({"ev":"ready","gpu":gpu,"device":device})) }
                    Err(e) => { eprintln!("load: {e:?}"); emit(json!({"ev":"fatal","msg":"تعذّر تشغيل النموذج. قد يكون ملفه ناقصًا أو أن الذاكرة لا تكفي. جرّب نموذجًا أخف من الإعدادات."})) }
                }
            }
            Cmd::Job { id, path, lang, terms, spell } => {
                let Some(a) = asr.as_mut() else { emit(json!({"ev":"error","id":id,"msg":"النموذج غير جاهز."})); continue };
                emit(json!({"ev":"decoding","id":id}));
                let au = match audio::decode(Path::new(&path)) {
                    Ok(x) => x,
                    Err(m) => { emit(json!({"ev":"error","id":id,"msg":m})); continue }
                };
                emit(json!({"ev":"started","id":id,"duration":au.pcm.len() as f64 / audio::SR as f64,"warn":au.warn}));
                let t = Instant::now();
                match a.run(&au.pcm, &lang, &terms, &cancel, |s, e, t, d| emit(json!({"ev":"segment","id":id,"start":s,"end":e,"text":spell::arabic(t, spell),"done":d}))) {
                    Ok(true) => emit(json!({"ev":"done","id":id,"took":t.elapsed().as_secs_f64()})),
                    Ok(false) => emit(json!({"ev":"cancelled","id":id})),
                    Err(e) => { eprintln!("run: {e:?}"); emit(json!({"ev":"failed","id":id,"msg":"توقف التفريغ بسبب خطأ في المحرك."})) }
                }
            }
            Cmd::Live { id, path, lang, terms, spell } => {
                let Some(a) = asr.as_mut() else { emit(json!({"ev":"error","id":id,"msg":"النموذج غير جاهز."})); continue };
                if let Err(e) = a.warm(&cancel) { eprintln!("warm: {e:?}"); emit(json!({"ev":"failed","id":id,"msg":"تعذّر تشغيل النموذج."})); continue }
                if cancel.load(Ordering::Relaxed) { emit(json!({"ev":"cancelled","id":id})); continue }
                let tick = move |t: f64, l: f32| emit(json!({"ev":"level","id":id,"t":t,"level":l}));
                let (mut mic, name) = match mic::Mic::start(path.into(), stop.clone(), tick) {
                    Ok(x) => x,
                    Err(m) => { emit(json!({"ev":"error","id":id,"msg":m})); continue }
                };
                emit(json!({"ev":"mic","id":id,"name":name}));
                let r = a.live(&mic, &lang, &terms, &cancel, |s, e, t, fin| emit(json!({"ev":if fin {"segment"} else {"partial"},"id":id,"start":s,"end":e,"text":spell::arabic(t, spell),"done":e})));
                stop.store(true, Ordering::Relaxed); // عند الخطأ أيضًا، ليُغلق الميكروفون والملف
                mic.join();
                match r {
                    Ok(true) => emit(json!({"ev":"done","id":id,"duration":mic.len() as f64 / audio::SR as f64,"warn":mic.warn()})),
                    Ok(false) => emit(json!({"ev":"cancelled","id":id})),
                    Err(e) => { eprintln!("live: {e:?}"); emit(json!({"ev":"failed","id":id,"msg":"توقفت الكتابة بسبب خطأ في المحرك."})) }
                }
            }
            Cmd::Stop | Cmd::Cancel => {}
        }
    }
}
