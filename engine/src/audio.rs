//! قراءة أي ملف صوت أو فيديو إلى عينات 16kHz أحادية.
//! Symphonia + libopus أولًا (تعمل على كل جهاز)، ثم Media Foundation في ويندوز للصيغ الباقية.
use rubato::{FftFixedIn, Resampler};
use std::{fs::File, path::Path};
use symphonia::core::{
    audio::SampleBuffer, codecs::{CodecRegistry, DecoderOptions, CODEC_TYPE_NULL}, errors::Error as SErr,
    formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

pub const SR: usize = 16_000;

pub struct Audio {
    pub pcm: Vec<f32>,
    pub warn: Option<String>,
}

const CORRUPT: &str = "تعذّرت قراءة الملف. يبدو أنه تالف أو أن صيغته غير مدعومة.";
const NO_AUDIO: &str = "لا يحتوي هذا الملف على صوت.";

/// يحوّل إلى 16kHz أثناء القراءة، فلا يُحتفظ بالصوت الأصلي كاملًا في الذاكرة.
struct Sink {
    out: Vec<f32>,
    buf: Vec<f32>,
    rate: usize,
    rs: Option<FftFixedIn<f32>>,
}

impl Sink {
    fn new() -> Self {
        Sink { out: vec![], buf: vec![], rate: 0, rs: None }
    }
    fn push(&mut self, inter: &[f32], ch: usize, rate: usize) -> Result<(), String> {
        if ch == 0 || rate == 0 {
            return Ok(());
        }
        if rate != self.rate {
            self.flush();
            self.rate = rate;
            self.rs = if rate == SR { None } else {
                Some(FftFixedIn::new(rate, SR, 4096, 1, 1).map_err(|_| CORRUPT.to_string())?)
            };
        }
        let mono = inter.chunks_exact(ch).map(|f| {
            let s = f.iter().sum::<f32>() / ch as f32;
            if s.is_finite() { s } else { 0.0 }
        });
        if self.rs.is_none() {
            self.out.extend(mono);
            return Ok(());
        }
        self.buf.extend(mono);
        let rs = self.rs.as_mut().unwrap();
        let mut at = 0;
        while self.buf.len() - at >= rs.input_frames_next() {
            let n = rs.input_frames_next();
            if let Ok(o) = rs.process(&[&self.buf[at..at + n]], None) {
                self.out.extend_from_slice(&o[0]);
            }
            at += n;
        }
        self.buf.drain(..at);
        Ok(())
    }
    fn flush(&mut self) {
        if let Some(rs) = self.rs.as_mut() {
            if !self.buf.is_empty() {
                let want = self.buf.len() * SR / self.rate;
                if let Ok(o) = rs.process_partial(Some(&[&self.buf[..]]), None) {
                    let n = o[0].len().min(want + rs.output_delay());
                    self.out.extend_from_slice(&o[0][..n]);
                }
            }
        }
        self.buf.clear();
    }
}

pub fn decode(path: &Path) -> Result<Audio, String> {
    let meta = std::fs::metadata(path).map_err(|_| "الملف غير موجود. ربما نُقل أو حُذف بعد إضافته.".to_string())?;
    if meta.len() == 0 {
        return Err("الملف فارغ (حجمه صفر).".into());
    }
    if File::open(path).is_err() {
        return Err("لا توجد صلاحية لقراءة الملف، أو أن برنامجًا آخر يستخدمه.".into());
    }
    let first = with_symphonia(path);
    let res = match first {
        Ok(a) if a.pcm.len() >= SR / 10 => Ok(a),
        other => {
            let msg = other.err().unwrap_or_else(|| CORRUPT.into());
            #[cfg(windows)]
            match crate::mf::decode(path) {
                Ok(pcm) if pcm.len() >= SR / 10 => Ok(Audio { pcm, warn: None }),
                _ => Err(msg),
            }
            #[cfg(not(windows))]
            Err(msg)
        }
    };
    res
}

fn with_symphonia(path: &Path) -> Result<Audio, String> {
    let mut reg = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut reg);
    reg.register_all::<symphonia_adapter_libopus::OpusDecoder>();
    let file = File::open(path).map_err(|_| CORRUPT.to_string())?;
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(&e.to_lowercase());
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut fmt = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|_| CORRUPT.to_string())?
        .format;
    // أول مسار صوتي له فاكّ ترميز؛ مسارات الفيديو تُتجاهل
    let audio_like = fmt.tracks().iter().any(|t| t.codec_params.sample_rate.is_some());
    let (id, mut dec, expected) = fmt.tracks().iter()
        .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .find_map(|t| {
            let d = reg.make(&t.codec_params, &DecoderOptions::default()).ok()?;
            let p = &t.codec_params;
            let exp = p.n_frames.zip(p.time_base).map(|(n, tb)| { let t = tb.calc_time(n); t.seconds as f64 + t.frac });
            Some((t.id, d, exp))
        })
        .ok_or_else(|| if audio_like { CORRUPT.to_string() } else { NO_AUDIO.to_string() })?;
    let mut sink = Sink::new();
    let mut bad = 0u32;
    loop {
        let pkt = match fmt.next_packet() {
            Ok(p) => p,
            Err(SErr::ResetRequired) => { dec.reset(); continue; }
            Err(_) => break, // نهاية الملف، أو انقطاعه: نحتفظ بما قُرئ
        };
        if pkt.track_id() != id {
            continue;
        }
        match dec.decode(&pkt) {
            Ok(b) => {
                let spec = *b.spec();
                let mut sb = SampleBuffer::<f32>::new(b.capacity() as u64, spec);
                sb.copy_interleaved_ref(b);
                sink.push(sb.samples(), spec.channels.count(), spec.rate as usize)?;
            }
            Err(SErr::DecodeError(_)) | Err(SErr::IoError(_)) => bad += 1,
            Err(_) => break,
        }
    }
    sink.flush();
    let got = sink.out.len() as f64 / SR as f64;
    if got < 0.1 {
        return Err(CORRUPT.into());
    }
    let warn = match expected {
        Some(e) if e - got > (e * 0.05).max(5.0) => Some(format!("الملف تالف جزئيًا: قُرئت {:.1} دقيقة من أصل {:.1}.", got / 60.0, e / 60.0)),
        _ if bad > 50 => Some("في الملف أجزاء تالفة تُجاوزت، وقد ينقص النص عندها.".into()),
        _ => None,
    };
    Ok(Audio { pcm: sink.out, warn })
}
