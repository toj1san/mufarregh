//! التحديث من داخل التطبيق: فحص صفحة الإصدارات، وتحميل موقّع، ثم تثبيت وإعادة تشغيل.
use crate::App;
use serde_json::{json, Value};
use std::{sync::Mutex, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// التحديث المحمَّل والمتحقق من توقيعه، بانتظار التثبيت
pub type Slot = Mutex<Option<(Update, Vec<u8>)>>;

/// يعيد null إن لم يوجد جديد. وإن وُجد حمّله ثم أعاد رقمه.
#[tauri::command]
pub async fn check_update(app: AppHandle, a: State<'_, App>) -> Result<Value, String> {
    const NET: &str = "تعذّر الوصول إلى صفحة التحديثات. تأكد من الإنترنت ثم حاول مجددًا.";
    let mut b = app.updater_builder().timeout(Duration::from_secs(900));
    // للاختبار فقط. التوقيع يُفحص في كل الأحوال، فلا يُقبل ملف من جهة أخرى
    if let Some(u) = std::env::var("MUFARREGH_UPDATE_URL").ok().and_then(|u| u.parse().ok()) {
        b = b.endpoints(vec![u]).map_err(|e| e.to_string())?;
    }
    let up = b.build().map_err(|e| e.to_string())?;
    let Some(u) = up.check().await.map_err(|e| { eprintln!("update: {e}"); NET })? else { return Ok(Value::Null) };
    let info = json!({ "version": u.version, "notes": u.body });
    if a.upd.lock().unwrap().as_ref().is_some_and(|x| x.0.version == u.version) { return Ok(info) }
    let _ = app.emit("update", json!({ "version": u.version, "pct": 0 }));
    let (mut have, mut tick, v, h) = (0u64, Instant::now(), u.version.clone(), app.clone());
    let data = u.download(move |n, total| {
        have += n as u64;
        if tick.elapsed().as_millis() > 200 {
            tick = Instant::now();
            let _ = h.emit("update", json!({ "version": v, "pct": have * 100 / total.unwrap_or(have).max(1) }));
        }
    }, || {}).await.map_err(|e| { eprintln!("update: {e}"); "تعذّر تحميل التحديث. سيحاول التطبيق مرة أخرى لاحقًا." })?;
    *a.upd.lock().unwrap() = Some((u, data));
    Ok(info)
}

/// يغلق التطبيق ويثبّت التحديث ثم يعيد فتحه.
#[tauri::command]
pub fn install_update(a: State<App>) -> Result<(), String> {
    if a.eng.busy() { return Err("انتظر انتهاء التحويل أولًا.".into()) }
    let s = a.upd.lock().unwrap();
    let (u, data) = s.as_ref().ok_or("لا يوجد تحديث جاهز.")?;
    a.eng.stop(); // ليتمكن المثبّت من استبدال ملفات المحرك
    u.install(data).map_err(|e| { eprintln!("update: {e}"); "تعذّر تثبيت التحديث. حمّله من صفحة التطبيق.".into() })
}
