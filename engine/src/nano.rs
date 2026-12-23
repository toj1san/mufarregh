//! النموذج السريع (Cohere Transcribe nano) عبر مكتبة nano.dll المنفصلة. يعمل على المعالج في كل جهاز.
use crate::audio::SR;
use anyhow::{anyhow, bail, Result};
use libloading::Library;
use std::{ffi::{c_char, c_int, c_void, CStr, CString}, sync::{atomic::AtomicBool, Arc}};

type Stop = unsafe extern "C" fn(*mut c_void) -> bool;
type Run = unsafe extern "C" fn(*mut c_void, *const f32, c_int, *const c_char, bool, Stop, *mut c_void) -> c_int;

pub struct Nano {
    s: *mut c_void,
    run: Run,
    text: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    words: unsafe extern "C" fn(*mut c_void) -> c_int,
    word: unsafe extern "C" fn(*mut c_void, c_int, *mut i64, *mut i64) -> *const c_char,
    close: unsafe extern "C" fn(*mut c_void),
    /// المختلط: هل كان آخر كلام عربيًا؟ يبدأ التفريغ بلغته، وتُعاد الجملة إن تبيّن العكس.
    arabic: bool,
    _lib: Library,
}

/// ملفات GGUF للنموذج السريع، وما عداها لـ whisper.cpp
pub fn is_model(p: &str) -> bool {
    let mut b = [0u8; 4];
    std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok() && &b == b"GGUF"
}

impl Nano {
    pub fn load(model: &str, threads: i32) -> Result<Self> {
        let modern = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2");
        let dll = std::env::current_exe()?.with_file_name(if modern && std::env::var_os("MUFARREGH_COMPAT").is_none() { "nano.dll" } else { "nano-compat.dll" });
        unsafe {
            let l = Library::new(&dll)?;
            let open = *l.get::<unsafe extern "C" fn(*const c_char, c_int) -> *mut c_void>(b"mf_open")?;
            let (run, text, words, word, close) = (*l.get(b"mf_run")?, *l.get(b"mf_text")?, *l.get(b"mf_words")?, *l.get(b"mf_word")?, *l.get(b"mf_close")?);
            let s = open(CString::new(model)?.as_ptr(), threads.min(6)); // أكثر من ستة لا يسرّع
            if s.is_null() { bail!("nano: model did not load") }
            Ok(Nano { s, run, text, words, word, close, arabic: true, _lib: l })
        }
    }

    fn once(&mut self, pcm: &[f32], lang: Option<&str>, words: bool, cancel: &Arc<AtomicBool>) -> Result<bool> {
        let l = lang.map(CString::new).transpose()?;
        let r = unsafe { (self.run)(self.s, pcm.as_ptr(), pcm.len() as c_int, l.as_ref().map_or(std::ptr::null(), |x| x.as_ptr()), words, crate::asr::aborted, Arc::as_ptr(cancel) as *mut c_void) };
        match r { 0 => Ok(true), 1 => Ok(false), _ => Err(anyhow!("nano: run")) }
    }

    /// أسطر (بداية، نهاية بالسنتي ثانية، نص). `fin` يطلب توقيت الكلمات لتقسيم الأسطر. None عند الإلغاء.
    /// `skip` عينات من كلام سابق في أول `pcm`، تُعطى للنموذج سياقًا ولا تُكتب.
    pub fn lines(&mut self, pcm: &[f32], lang: &str, fin: bool, skip: usize, cancel: &Arc<AtomicBool>) -> Result<Option<Vec<(i64, i64, String)>>> {
        let has_ar = |t: &str| t.chars().any(arabic);
        if lang != "mixed" { if !self.once(pcm, Some(lang), fin, cancel)? { return Ok(None) } }
        else {
            let first = self.arabic;
            if !self.once(pcm, first.then_some("ar"), fin, cancel)? { return Ok(None) }
            let t = self.full();
            if !t.is_empty() && has_ar(&t) != first { // تغيّرت اللغة
                if !self.once(pcm, (!first).then_some("ar"), fin, cancel)? { return Ok(None) }
                if fin { self.arabic = !first }
            }
        }
        let end = (pcm.len() * 100 / SR) as i64;
        let mut w: Vec<(i64, i64, String)> = vec![];
        if fin {
            for i in 0..unsafe { (self.words)(self.s) } {
                let (mut a, mut b) = (0i64, 0i64);
                let p = unsafe { (self.word)(self.s, i, &mut a, &mut b) };
                if !p.is_null() { w.push((a / 10, b / 10, unsafe { CStr::from_ptr(p) }.to_string_lossy().trim().into())) }
            }
        }
        if skip > 0 {
            if w.is_empty() { return self.lines(&pcm[skip..], lang, fin, 0, cancel) } // بلا توقيت لا يُعرف أين انتهى السياق
            let k = (skip * 100 / SR) as i64;
            w.retain(|x| (x.0 + x.1) / 2 >= k);
            for x in &mut w { x.0 = (x.0 - k).max(0); x.1 = (x.1 - k).max(0) }
        } else if w.is_empty() { w = self.full().split_whitespace().map(|t| (0, end, t.to_string())).collect(); }
        w.retain(|x| !x.2.is_empty());
        unloop(&mut w);
        tidy(&mut w);
        Ok(Some(split(&w, fin)))
    }

    fn full(&self) -> String { unsafe { let p = (self.text)(self.s); if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().trim().into() } } }
}
impl Drop for Nano { fn drop(&mut self) { unsafe { (self.close)(self.s) } } }

fn arabic(c: char) -> bool { matches!(c as u32, 0x621..=0x64a | 0x66e..=0x6d3) }

/// «ال budget» و«الbudget» ← «الـ budget»، و«وchapter» ← «و chapter». تنسيق فقط، بلا تغيير كلمة.
fn tidy(w: &mut [(i64, i64, String)]) {
    for i in 0..w.len() {
        let t = &w[i].2;
        let k = t.char_indices().take_while(|c| arabic(c.1)).last().map_or(0, |c| c.0 + c.1.len_utf8());
        let (a, rest) = t.split_at(k);
        let latin = |s: &str| s.starts_with(|c: char| c.is_ascii_alphabetic());
        let art = matches!(a, "ال" | "وال" | "بال" | "فال" | "كال");
        if latin(rest) && k > 0 { w[i].2 = format!("{a}{} {rest}", if art { "ـ" } else { "" }) }
        else if art && rest.is_empty() && w.get(i + 1).is_some_and(|n| latin(&n.2)) { w[i].2.push('ـ') }
    }
}

/// النموذج قد يعلق على عبارة ويكررها. تُترك مرة واحدة إذا تكررت أربع مرات متتالية (والكلمة المفردة ثماني مرات).
fn unloop(w: &mut Vec<(i64, i64, String)>) {
    let mut i = 0;
    while i < w.len() {
        for n in 1..=12usize {
            let same = |k: usize| i + (k + 1) * n <= w.len() && (0..n).all(|j| w[i + j].2 == w[i + k * n + j].2);
            let mut k = 1;
            while same(k) { k += 1 }
            if k >= if n == 1 { 8 } else { 4 } { w.drain(i + n..i + k * n); break }
        }
        i += 1;
    }
}

/// أسطر قصيرة تصلح للترجمة: عند نهاية الجملة أو الوقفة، وإلا عند 14 كلمة.
fn split(w: &[(i64, i64, String)], fin: bool) -> Vec<(i64, i64, String)> {
    let mut v: Vec<(i64, i64, String)> = vec![];
    let mut n = 0;
    for (i, x) in w.iter().enumerate() {
        let new = i == 0 || fin && { let p = &w[i - 1]; n >= 14 || x.0 - p.1 >= 80 || (n >= 3 && p.2.ends_with(['.', '؟', '?', '!'])) || (n >= 9 && p.2.ends_with(['،', ','])) };
        if new { v.push((x.0, x.1.max(x.0), x.2.clone())); n = 1 }
        else { let l = v.last_mut().unwrap(); l.2.push(' '); l.2.push_str(&x.2); l.1 = l.1.max(x.1); n += 1 }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(t: &str) -> Vec<(i64, i64, String)> { t.split(' ').enumerate().map(|(i, x)| (i as i64 * 40, i as i64 * 40 + 30, x.into())).collect() }
    fn j(w: &[(i64, i64, String)]) -> String { w.iter().map(|x| x.2.as_str()).collect::<Vec<_>>().join(" ") }
    #[test]
    fn article() {
        let mut a = w("وقال إن ال budget والbug في بال password وchapter four. قال الكويز ال");
        tidy(&mut a);
        assert_eq!(j(&a), "وقال إن الـ budget والـ bug في بالـ password و chapter four. قال الكويز ال");
    }
    #[test]
    fn loops() {
        let mut a = w("كان في إطار الأرض في إطار الأرض في إطار الأرض في إطار الأرض ثم لا لا لا انتهى"); // ثلاث مرات كلام طبيعي
        unloop(&mut a);
        assert_eq!(j(&a), "كان في إطار الأرض ثم لا لا لا انتهى");
    }
    #[test]
    fn lines() {
        let v = split(&w("هذه جملة أولى. وهذه الثانية طويلة a b c d e f g h i j k l m n"), true);
        assert_eq!((v[0].2.as_str(), v.len()), ("هذه جملة أولى.", 3));
        assert_eq!(split(&w("أ ب. ج د"), false).len(), 1);
    }
}
