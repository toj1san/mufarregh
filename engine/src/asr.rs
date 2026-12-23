//! التفريغ: كشف الكلام، تقطيع إلى نوافذ عند الصمت، ثم Whisper مع عبارة مختلطة في كل نافذة.
use crate::{audio::SR, mic::Mic, nano::{self, Nano}};
use anyhow::Result;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use whisper_rs::*;

/// أسلوب الكتابة المطلوب. تُمرَّر مع كل نافذة لأن أثرها يزول بعد 30 ثانية (docs/comparison.md).
pub const MIXED: &str = "افتح الـ laptop وشغّل الـ browser، وبعدين أرسل الـ link في الـ group. عندي call مع الـ manager بخصوص الـ project، والـ report فيه error. Okay, sounds good، وش رايك؟";
const GHOSTS: [&str; 8] = ["نانسي قنقر", "اشتركوا في القناة", "لا تنسوا الاشتراك", "amara.org", "thanks for watching", "thank you for watching", "sous-titres réalisés", "subtitles by"];
const WIN: usize = 28 * SR;

pub struct Asr {
    core: Core,
    vad: WhisperVadContext,
    threads: i32,
    pub quality: Quality,
    cold: bool,
}

/// Whisper للدقة، وnano للسرعة على المعالج
enum Core { Whisper(WhisperContext, WhisperState), Nano(Nano) }

#[derive(Clone, Copy, PartialEq)]
pub enum Quality { Fast, Best }

impl Asr {
    pub fn load(model: &str, vad: &str, gpu: bool, threads: i32, quality: Quality) -> Result<Self> {
        let core = if nano::is_model(model) { Core::Nano(Nano::load(model, threads)?) } else {
            let mut p = WhisperContextParameters::default();
            p.use_gpu(gpu).flash_attn(gpu);
            let ctx = WhisperContext::new_with_params(model, p)?;
            let state = ctx.create_state()?;
            Core::Whisper(ctx, state)
        };
        let mut vp = WhisperVadContextParams::new();
        vp.set_n_threads(threads.min(4));
        let vad = WhisperVadContext::new(vad, vp)?;
        Ok(Asr { core, vad, threads, quality, cold: gpu })
    }

    /// مواضع الكلام بالعينات. يُشغَّل الكشف على نسخة موحّدة المستوى حتى لا يُحذف الكلام الخافت.
    fn speech(&mut self, a: &[f32], th: f32, gap: i32, pad: i32) -> Result<Vec<(usize, usize)>> {
        let mut p = WhisperVadParams::new();
        p.set_threshold(th);
        p.set_min_silence_duration(gap);
        p.set_min_speech_duration(100);
        p.set_speech_pad(pad);
        let segs = self.vad.segments_from_samples(p, &level(a))?;
        let mut v: Vec<(usize, usize)> = vec![];
        for s in segs {
            let (st, en) = ((s.start * 160.0) as usize, ((s.end * 160.0) as usize).min(a.len()));
            match v.last_mut() {
                Some(l) if st <= l.1 => l.1 = l.1.max(en),
                _ if en > st => v.push((st, en)),
                _ => {}
            }
        }
        Ok(v)
    }

    /// هل يظهر العربي في النافذة التي فُرّغت للتو؟ نتيجة المشفّر محفوظة، فالفحص شبه مجاني.
    fn arabic_now(&mut self) -> Result<bool> {
        let Core::Whisper(_, state) = &mut self.core else { return Ok(true) };
        let (_, probs) = state.lang_detect(0, self.threads as usize)?;
        Ok(probs.get(get_lang_id("ar").unwrap_or(0) as usize).copied().unwrap_or(0.0) >= 0.10)
    }

    /// يفحص نافذتين أخريين قبل الحكم بأن الملف كله بلا عربي.
    fn arabic_later(&mut self, wins: &[Window]) -> Result<bool> {
        for i in [wins.len() / 3, wins.len() * 2 / 3] {
            if i == 0 { continue }
            let Core::Whisper(_, state) = &mut self.core else { return Ok(true) };
            state.pcm_to_mel(&wins[i].pcm, self.threads as usize)?;
            if self.arabic_now()? { return Ok(true) }
        }
        Ok(false)
    }

    /// يفرّغ نافذة واحدة ويترك النتيجة في الحالة. `max` حد الكلمات للكتابة المباشرة (0 = ملف عادي). يعيد false عند الإلغاء.
    fn whisper(&mut self, pcm: &[f32], lang: &str, prompt: &str, greedy: bool, max: i32, cancel: &Arc<AtomicBool>) -> Result<bool> {
        let Core::Whisper(ctx, state) = &mut self.core else { unreachable!() };
        let mut p = FullParams::new(if greedy { SamplingStrategy::Greedy { best_of: 1 } } else { SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 } });
        p.set_n_threads(self.threads);
        let turbo = ctx.model_n_text_layer() <= 6;
        if self.quality == Quality::Fast || !turbo { p.set_audio_ctx(audio_ctx(pcm.len())) }
        p.set_language(Some(lang));
        p.set_translate(false);
        p.set_no_context(true);
        p.set_initial_prompt(prompt);
        p.set_suppress_blank(true);
        if max > 0 { // مباشر: حد للطول وبلا إعادة محاولات، حتى لا يعلق على همهمة
            p.set_max_tokens(max);
            p.set_temperature_inc(0.0);
        }
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_print_special(false);
        // set_abort_callback_safe في whisper-rs 0.16 تقرأ مؤشرًا من نوع خاطئ، لذلك نربطها مباشرة
        unsafe {
            p.set_abort_callback(Some(aborted));
            p.set_abort_callback_user_data(Arc::as_ptr(cancel) as *mut std::ffi::c_void);
        }
        let r = state.full(p, pcm);
        if cancel.load(Ordering::Relaxed) { return Ok(false) }
        Ok(r.map(|_| true)?)
    }

    /// أسطر آخر نافذة (بداية ونهاية بالسنتي ثانية) بعد حذف الجمل الوهمية المعروفة والتكرار.
    fn lines(&self) -> Result<Vec<(i64, i64, String)>> {
        let Core::Whisper(_, state) = &self.core else { unreachable!() };
        let mut v: Vec<(i64, i64, String)> = vec![];
        for s in state.as_iter() {
            let t = s.to_str_lossy()?.trim().to_string();
            let ghost = t.chars().count() < 80 && { let l = t.to_lowercase(); GHOSTS.iter().any(|g| l.contains(g)) }
                && (s.no_speech_probability() > 0.4 || logprob(&s) < -0.7);
            if t.is_empty() || ghost || (v.last().is_some_and(|l| l.2 == t) && t.split_whitespace().count() > 3) {
                continue; // تكرار حرفي لجملة طويلة متتالية = حلقة، لا كلام
            }
            v.push((s.start_timestamp(), s.end_timestamp(), t));
        }
        Ok(v)
    }

    /// أول تفريغ على كرت الشاشة يتأخر ثوانٍ لتجهيزه. يُنفَّذ قبل فتح الميكروفون حتى لا يفوت أول الكلام.
    pub fn warm(&mut self, cancel: &Arc<AtomicBool>) -> Result<()> {
        if std::mem::take(&mut self.cold) {
            for n in [2, 10] { self.whisper(&vec![0.0; n * SR], "ar", MIXED, self.quality == Quality::Fast, 8, cancel)?; }
        }
        Ok(())
    }

    /// التفريغ أثناء التسجيل. يعاد تفريغ الجملة الجارية كلما وصل صوت جديد (`fin` = false)، وتُثبَّت عند الوقفة.
    /// الجهاز البطيء يتخطى المؤقت ويكتب جملة جملة، ويجمع ما تراكم في نافذة واحدة حتى يلحق بالمتكلم.
    pub fn live(&mut self, mic: &Mic, lang: &str, terms: &str, cancel: &Arc<AtomicBool>, mut on: impl FnMut(f64, f64, &str, bool)) -> Result<bool> {
        let mixed = lang == "mixed";
        if let Core::Nano(n) = &mut self.core { n.foreign = 0 }
        let terms: String = terms.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let prompt = if mixed { format!("{MIXED} {terms}") } else { terms };
        let (mut base, mut seen, mut slow, mut arabic, mut wait) = (0usize, 0usize, false, false, SR * 3 / 10);
        loop {
            if cancel.load(Ordering::Relaxed) { return Ok(false) }
            let end = mic.ended(); // قبل قراءة الطول، حتى لا يفوت آخر الصوت
            if !end && mic.len() < seen + wait { std::thread::sleep(std::time::Duration::from_millis(20)); continue }
            let a = mic.since(base);
            seen = base + a.len();
            if a.len() < SR / 10 { if end { return Ok(true) } continue }
            let sp = self.speech(&a, 0.45, 250, 120)?;
            let Some((from, to, fin)) = cut(&a, &sp, end) else {
                if end { return Ok(true) }
                base += a.len().saturating_sub(SR / 2);
                continue;
            };
            if !fin && (slow || to - from < SR * 7 / 10) { continue } // أقل من ذلك يُكتب غالبًا كلامًا وهميًا
            let t = std::time::Instant::now();
            let mut pcm = a[from..to].to_vec();
            let v = if let Core::Nano(n) = &mut self.core {
                let Some(v) = n.lines(&pcm, lang, fin, cancel)? else { return Ok(false) };
                v
            } else {
                if pcm.len() < SR * 11 / 10 { pcm.resize(SR * 11 / 10, 0.0) }
                let max = 16 + (pcm.len() / SR * 12) as i32;
                let greedy = !fin || self.quality == Quality::Fast;
                if !self.whisper(&pcm, if mixed { "ar" } else { lang }, prompt.trim(), greedy, max, cancel)? { return Ok(false) }
                if mixed && !arabic { // حتى يُسمع كلام عربي، تُكتب كل جملة بلغتها
                    if self.arabic_now()? { arabic = fin }
                    else if !self.whisper(&pcm, "auto", prompt.trim(), greedy, max, cancel)? { return Ok(false) }
                }
                self.lines()?
            };
            let took = t.elapsed().as_secs_f32();
            slow = took > 1.5;
            wait = (SR * 3 / 10).max((took * 1.5 * SR as f32) as usize); // يترك للجهاز الضعيف متنفسًا بين محاولة وأخرى
            let at = |cs: i64| (base + (from + cs.max(0) as usize * SR / 100).min(to)) as f64 / SR as f64;
            if fin {
                for (x, y, t) in &v { on(at(*x), at(*y).max(at(*x)), t, true) }
                if v.is_empty() { on(at(0), at(0), "", true) }
                base += to;
            } else if !v.is_empty() {
                let t = v.iter().map(|l| l.2.as_str()).collect::<Vec<_>>().join(" ");
                on(at(0), to as f64 / SR as f64 + base as f64 / SR as f64, &t, false);
            }
        }
    }

    /// `on(start, end, text, done)` بالثواني. يعيد false عند الإلغاء.
    pub fn run(&mut self, pcm: &[f32], lang: &str, terms: &str, cancel: &Arc<AtomicBool>,
               mut on: impl FnMut(f64, f64, &str, f64)) -> Result<bool> {
        let sp = self.speech(pcm, 0.3, 1000, 400)?;
        // النموذج السريع يُسقط جملًا كاملة إذا تغيّرت اللغة داخل نافذة طويلة، فتُقطع نوافذه عند الوقفات
        let wins = if matches!(self.core, Core::Nano(_)) {
            let sp = self.speech(pcm, 0.3, 350, 150)?;
            windows(pcm, &sp, 12 * SR, SR * 6 / 10)
        } else { windows(pcm, &sp, WIN, usize::MAX) };
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let terms: String = terms.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let mixed = lang == "mixed";
        if let Core::Nano(n) = &mut self.core { n.foreign = 0 }
        let prompt = if mixed { format!("{MIXED} {terms}") } else { terms };
        let prompt = prompt.trim();
        // المختلط يبدأ بالعربية (الأدق للكلام المختلط)، ويتحول إلى الكشف التلقائي إن خلا الملف من العربي
        let mut lang = if mixed { "ar" } else { lang };
        let mut i = 0;
        while i < wins.len() {
            let w = &wins[i];
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            if let Core::Nano(n) = &mut self.core {
                let Some(v) = n.lines(&w.pcm, if mixed { "mixed" } else { lang }, true, cancel)? else { return Ok(false) };
                emit(&mut on, w, v);
                i += 1;
                continue;
            }
            if !self.whisper(&w.pcm, lang, prompt, self.quality == Quality::Fast, 0, cancel)? { return Ok(false) }
            if mixed && i == 0 && lang == "ar" && !self.arabic_now()? && !self.arabic_later(&wins)? {
                lang = "auto"; // تُعاد النافذة الأولى بلغتها
                continue;
            }
            emit(&mut on, w, self.lines()?);
            i += 1;
        }
        Ok(true)
    }
}

fn emit(on: &mut impl FnMut(f64, f64, &str, f64), w: &Window, v: Vec<(i64, i64, String)>) {
    for (x, y, t) in v {
        let (a, b) = (w.at(x), w.at(y));
        on(a, b.max(a), &t, b.max(a));
    }
    on(0.0, 0.0, "", w.map.last().map_or(0.0, |m| (m.1 + m.2) as f64 / SR as f64));
}

/// ما الذي يُفرَّغ الآن من الصوت المتراكم؟ (بداية، نهاية، هل يُثبَّت). None إن لم يوجد كلام.
fn cut(a: &[f32], sp: &[(usize, usize)], end: bool) -> Option<(usize, usize, bool)> {
    const PAUSE: usize = SR * 45 / 100; // يضاف إليها هامش الكشف من الجهتين، فالوقفة الفعلية نحو 0.6 ثانية
    const LONG: usize = 12 * SR;
    let from = sp.first()?.0;
    let gap = |i: usize| sp.get(i + 1).map_or(a.len(), |n| n.0) - sp[i].1;
    let fits = |i: &usize| sp[*i].1 - from <= WIN;
    let last = sp.len() - 1;
    if let Some(i) = (0..sp.len()).rev().filter(fits).find(|&i| gap(i) >= PAUSE || (end && i == last)) { return Some((from, sp[i].1, true)) }
    let to = sp[last].1;
    if to - from < LONG { return Some((from, to, false)) }
    // كلام متصل طويل: أي وقفة قصيرة تكفي، وإلا فأهدأ لحظة
    if let Some(i) = (0..last).rev().filter(fits).find(|&i| sp[i].1 - from >= LONG / 3) { return Some((from, sp[i].1, true)) }
    let (w, hi) = (SR / 5, (to - SR).min(from + WIN - SR));
    let x = (from + LONG / 2..hi).step_by(w / 4).min_by(|&x, &y| energy(&a[x..x + w]).total_cmp(&energy(&a[y..y + w])))?;
    Some((from, x + w / 2, true))
}

/// طول سياق المشفّر (وحدة = 20 ميلي ثانية) على قدر النافذة بدل 30 ثانية كاملة: يسرّع المقاطع القصيرة كثيرًا.
/// قيس على large-v3 بلا نقص في الدقة. نموذج turbo يخطئ أكثر معه، فلا يُستخدم له إلا في وضع «الأسرع».
fn audio_ctx(samples: usize) -> i32 {
    let n = (samples / 320 + 200).max(800).next_multiple_of(50);
    if n >= 1500 { 0 } else { n as i32 }
}

pub unsafe extern "C" fn aborted(flag: *mut std::ffi::c_void) -> bool {
    (*(flag as *const AtomicBool)).load(Ordering::Relaxed)
}

fn logprob(s: &WhisperSegment) -> f32 {
    let n = s.n_tokens().max(1);
    (0..s.n_tokens()).filter_map(|i| s.get_token(i)).map(|t| t.token_probability().max(1e-6).ln()).sum::<f32>() / n as f32
}

pub struct Window {
    pcm: Vec<f32>,
    /// (بداية داخل النافذة، بداية في الأصل، طول)
    map: Vec<(usize, usize, usize)>,
}

impl Window {
    /// من توقيت Whisper (سنتي ثانية داخل النافذة) إلى ثواني المقطع الأصلي
    fn at(&self, cs: i64) -> f64 {
        let x = cs.max(0) as usize * SR / 100;
        let m = self.map.iter().rev().find(|m| x >= m.0).unwrap_or(&self.map[0]);
        (m.1 + (x - m.0.min(x)).min(m.2)) as f64 / SR as f64
    }
}

/// يجمع مقاطع الكلام في نوافذ لا تتجاوز 28 ثانية. المقطع الأطول يُقص عند أهدأ نقطة.
/// `pause`: وقفة بهذا الطول تبدأ نافذة جديدة إذا بلغت الحالية ثانيتين.
fn windows(a: &[f32], sp: &[(usize, usize)], win: usize, pause: usize) -> Vec<Window> {
    let mut parts = vec![];
    for &(mut s, e) in sp {
        while e - s > win {
            let lo = s + win * 6 / 10;
            let w = SR / 5;
            let cut = (lo..s + win - w).step_by(w / 4)
                .min_by(|&x, &y| energy(&a[x..x + w]).total_cmp(&energy(&a[y..y + w]))).unwrap() + w / 2;
            parts.push((s, cut));
            s = cut;
        }
        parts.push((s, e));
    }
    let mut out: Vec<Window> = vec![];
    for (s, e) in parts {
        if out.last().map_or(true, |w| w.pcm.len() + e - s > win || (w.pcm.len() >= 2 * SR && w.map.last().is_some_and(|m| s - (m.1 + m.2) >= pause))) {
            out.push(Window { pcm: vec![], map: vec![] });
        }
        let w = out.last_mut().unwrap();
        w.map.push((w.pcm.len(), s, e - s));
        w.pcm.extend_from_slice(&a[s..e]);
    }
    for w in &mut out { // whisper.cpp يتجاهل ما دون الثانية
        let min = SR * 11 / 10;
        if w.pcm.len() < min { w.pcm.resize(min, 0.0) }
    }
    out
}

fn energy(x: &[f32]) -> f32 {
    x.iter().map(|v| v * v).sum()
}

fn level(a: &[f32]) -> Vec<f32> {
    let n = SR / 2;
    let rms: Vec<f32> = a.chunks(n).map(|c| (energy(c) / c.len() as f32).sqrt()).collect();
    let gain: Vec<f32> = (0..rms.len()).map(|i| {
        let m = rms[i.saturating_sub(3)..(i + 4).min(rms.len())].iter().cloned().fold(0.0, f32::max);
        (0.1 / m.max(1e-6)).clamp(1.0, 60.0)
    }).collect();
    a.iter().enumerate().map(|(i, v)| {
        let x = (i as f32 / n as f32 - 0.5).max(0.0);
        let k = (x as usize).min(gain.len() - 1);
        let (g0, g1) = (gain[k], gain[(k + 1).min(gain.len() - 1)]);
        (v * (g0 + (g1 - g0) * (x - k as f32).clamp(0.0, 1.0))).clamp(-1.0, 1.0)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: usize = SR;
    #[test]
    fn live_cuts() {
        let a = vec![0.1; 40 * S];
        assert_eq!(cut(&a[..3 * S], &[], false), None);
        assert_eq!(cut(&a[..3 * S], &[(S, 3 * S)], false), Some((S, 3 * S, false))); // ما زال يتكلم
        assert_eq!(cut(&a[..3 * S], &[(S, 2 * S)], false), Some((S, 2 * S, true))); // وقفة
        assert_eq!(cut(&a[..3 * S], &[(S, 3 * S)], true), Some((S, 3 * S, true))); // انتهى التسجيل
        assert_eq!(cut(&a[..9 * S], &[(0, 3 * S), (4 * S, 6 * S), (7 * S, 9 * S)], false), Some((0, 6 * S, true))); // المتراكم دفعة واحدة
        let (f, t, fin) = cut(&a[..13 * S], &[(0, 13 * S)], false).unwrap(); // بلا وقفات
        assert!(f == 0 && fin && t >= 6 * S && t < 13 * S);
        for end in [false, true] { // متراكم أطول من نافذة: لا يتجاوز الحد ويتقدم دائمًا
            let (f, t, fin) = cut(&a, &[(0, 40 * S)], end).unwrap();
            assert!(f == 0 && fin && t > S && t <= WIN);
        }
    }
}
