//! التفريغ: كشف الكلام، تقطيع إلى نوافذ عند الصمت، ثم Whisper مع عبارة مختلطة في كل نافذة.
use crate::audio::SR;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use whisper_rs::*;

/// أسلوب الكتابة المطلوب. تُمرَّر مع كل نافذة لأن أثرها يزول بعد 30 ثانية (docs/comparison.md).
pub const MIXED: &str = "افتح الـ laptop وشغّل الـ browser، وبعدين أرسل الـ link في الـ group. عندي call مع الـ manager بخصوص الـ project، والـ report فيه error. Okay, sounds good، وش رايك؟";
const GHOSTS: [&str; 8] = ["نانسي قنقر", "اشتركوا في القناة", "لا تنسوا الاشتراك", "amara.org", "thanks for watching", "thank you for watching", "sous-titres réalisés", "subtitles by"];
const WIN: usize = 28 * SR;

pub struct Asr {
    ctx: WhisperContext,
    state: WhisperState,
    vad: WhisperVadContext,
    threads: i32,
    pub quality: Quality,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Quality { Fast, Best }

impl Asr {
    pub fn load(model: &str, vad: &str, gpu: bool, threads: i32, quality: Quality) -> Result<Self, WhisperError> {
        let mut p = WhisperContextParameters::default();
        p.use_gpu(gpu).flash_attn(gpu);
        let ctx = WhisperContext::new_with_params(model, p)?;
        let state = ctx.create_state()?;
        let mut vp = WhisperVadContextParams::new();
        vp.set_n_threads(threads.min(4));
        let vad = WhisperVadContext::new(vad, vp)?;
        Ok(Asr { ctx, state, vad, threads, quality })
    }

    /// مواضع الكلام بالعينات. يُشغَّل الكشف على نسخة موحّدة المستوى حتى لا يُحذف الكلام الخافت.
    fn speech(&mut self, a: &[f32]) -> Result<Vec<(usize, usize)>, WhisperError> {
        let mut p = WhisperVadParams::new();
        p.set_threshold(0.3);
        p.set_min_silence_duration(1000);
        p.set_min_speech_duration(100);
        p.set_speech_pad(400);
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
    fn arabic_now(&mut self) -> Result<bool, WhisperError> {
        let (_, probs) = self.state.lang_detect(0, self.threads as usize)?;
        Ok(probs.get(get_lang_id("ar").unwrap_or(0) as usize).copied().unwrap_or(0.0) >= 0.10)
    }

    /// يفحص نافذتين أخريين قبل الحكم بأن الملف كله بلا عربي.
    fn arabic_later(&mut self, wins: &[Window]) -> Result<bool, WhisperError> {
        for i in [wins.len() / 3, wins.len() * 2 / 3] {
            if i == 0 { continue }
            self.state.pcm_to_mel(&wins[i].pcm, self.threads as usize)?;
            if self.arabic_now()? { return Ok(true) }
        }
        Ok(false)
    }

    /// `on(start, end, text, done)` بالثواني. يعيد false عند الإلغاء.
    pub fn run(&mut self, pcm: &[f32], lang: &str, terms: &str, cancel: &Arc<AtomicBool>,
               mut on: impl FnMut(f64, f64, &str, f64)) -> Result<bool, WhisperError> {
        let sp = self.speech(pcm)?;
        let wins = windows(pcm, &sp);
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let terms: String = terms.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let mixed = lang == "mixed";
        let prompt = if mixed { format!("{MIXED} {terms}") } else { terms };
        let prompt = prompt.trim();
        // المختلط يبدأ بالعربية (الأدق للكلام المختلط)، ويتحول إلى الكشف التلقائي إن خلا الملف من العربي
        let mut lang = if mixed { "ar" } else { lang };
        let turbo = self.ctx.model_n_text_layer() <= 6;
        let mut i = 0;
        while i < wins.len() {
            let w = &wins[i];
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let strat = match self.quality {
                Quality::Best => SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 },
                Quality::Fast => SamplingStrategy::Greedy { best_of: 1 },
            };
            let mut p = FullParams::new(strat);
            p.set_n_threads(self.threads);
            if self.quality == Quality::Fast || !turbo { p.set_audio_ctx(audio_ctx(w.pcm.len())) }
            p.set_language(Some(lang));
            p.set_translate(false);
            p.set_no_context(true);
            p.set_initial_prompt(prompt);
            p.set_suppress_blank(true);
            p.set_print_progress(false);
            p.set_print_realtime(false);
            p.set_print_timestamps(false);
            p.set_print_special(false);
            // set_abort_callback_safe في whisper-rs 0.16 تقرأ مؤشرًا من نوع خاطئ، لذلك نربطها مباشرة
            unsafe {
                p.set_abort_callback(Some(aborted));
                p.set_abort_callback_user_data(Arc::as_ptr(cancel) as *mut std::ffi::c_void);
            }
            let r = self.state.full(p, &w.pcm);
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            r?;
            if mixed && i == 0 && lang == "ar" && !self.arabic_now()? && !self.arabic_later(&wins)? {
                lang = "auto"; // تُعاد النافذة الأولى بلغتها
                continue;
            }
            let mut last = String::new();
            for s in self.state.as_iter() {
                let t = s.to_str_lossy()?.trim().to_string();
                let ghost = t.chars().count() < 80 && { let l = t.to_lowercase(); GHOSTS.iter().any(|g| l.contains(g)) }
                    && (s.no_speech_probability() > 0.4 || logprob(&s) < -0.7);
                if t.is_empty() || ghost || (t == last && t.split_whitespace().count() > 3) {
                    continue; // تكرار حرفي لجملة طويلة متتالية = حلقة، لا كلام
                }
                let (a, b) = (w.at(s.start_timestamp()), w.at(s.end_timestamp()));
                on(a, b.max(a), &t, b.max(a));
                last = t;
            }
            on(0.0, 0.0, "", w.map.last().map_or(0.0, |m| (m.1 + m.2) as f64 / SR as f64));
            i += 1;
        }
        Ok(true)
    }
}

/// طول سياق المشفّر (وحدة = 20 ميلي ثانية) على قدر النافذة بدل 30 ثانية كاملة: يسرّع المقاطع القصيرة كثيرًا.
/// قيس على large-v3 بلا نقص في الدقة. نموذج turbo يخطئ أكثر معه، فلا يُستخدم له إلا في وضع «الأسرع».
fn audio_ctx(samples: usize) -> i32 {
    let n = (samples / 320 + 200).max(800).next_multiple_of(50);
    if n >= 1500 { 0 } else { n as i32 }
}

unsafe extern "C" fn aborted(flag: *mut std::ffi::c_void) -> bool {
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
fn windows(a: &[f32], sp: &[(usize, usize)]) -> Vec<Window> {
    let mut parts = vec![];
    for &(mut s, e) in sp {
        while e - s > WIN {
            let lo = s + WIN * 6 / 10;
            let w = SR / 5;
            let cut = (lo..s + WIN - w).step_by(w / 4)
                .min_by(|&x, &y| energy(&a[x..x + w]).total_cmp(&energy(&a[y..y + w]))).unwrap() + w / 2;
            parts.push((s, cut));
            s = cut;
        }
        parts.push((s, e));
    }
    let mut out: Vec<Window> = vec![];
    for (s, e) in parts {
        if out.last().map_or(true, |w| w.pcm.len() + e - s > WIN) {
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
