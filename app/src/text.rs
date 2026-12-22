//! المقاطع الزمنية ← فقرات، وربط النص المعدَّل بتوقيته الأصلي.
use serde::{Deserialize, Serialize};
use similar::{capture_diff_slices, Algorithm, DiffOp};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seg { pub start: f64, pub end: f64, pub text: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Para { pub start: f64, pub text: String, pub rtl: bool }

pub fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

/// فقرة فيها حضور عربي معتبر تُعرض من اليمين حتى لو بدأت بكلمة إنجليزية.
pub fn is_rtl(t: &str) -> bool {
    let w: Vec<&str> = t.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).collect();
    w.is_empty() || w.iter().filter(|w| w.chars().any(is_rtl_char)).count() * 4 >= w.len()
}

pub fn clock(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

fn para(start: f64, words: &[&str]) -> Para {
    let text = words.join(" ");
    Para { start, rtl: is_rtl(&text), text }
}

pub fn paragraphs(segs: &[Seg]) -> Vec<Para> {
    let mut out = vec![];
    let (mut buf, mut start, mut words): (Vec<&str>, f64, usize) = (vec![], 0.0, 0);
    for (i, s) in segs.iter().enumerate() {
        if i > 0 && !buf.is_empty() {
            let p = &segs[i - 1];
            let gap = s.start - p.end;
            let ended = p.text.trim_end().ends_with(['.', '!', '؟', '?', '…']);
            // انتقال كامل من لغة عربية إلى أجنبية أو العكس يبدأ فقرة، ليصح اتجاه كل منهما
            let turn = words >= 8 && ended && is_rtl(&p.text) != is_rtl(&s.text) && s.text.split_whitespace().count() >= 8;
            if gap >= 2.0 || turn || (words >= 45 && (ended || gap >= 0.6)) || words >= 90 {
                out.push(para(start, &buf));
                buf.clear();
                words = 0;
            }
        }
        if buf.is_empty() { start = s.start }
        buf.push(s.text.trim());
        words += s.text.split_whitespace().count();
    }
    if !buf.is_empty() { out.push(para(start, &buf)) }
    out
}

/// لكل كلمة في النص المعدّل: رقم المقطع الزمني الذي تنتمي إليه.
fn owners(segs: &[Seg], tok: &[&str]) -> Vec<usize> {
    let (mut src, mut own) = (vec![], vec![]);
    for (i, s) in segs.iter().enumerate() {
        for w in s.text.split_whitespace() { src.push(w); own.push(i) }
    }
    let mut res = vec![0; tok.len()];
    if src.is_empty() { return res }
    for op in capture_diff_slices(Algorithm::Myers, &src, tok) {
        match op {
            DiffOp::Equal { old_index, new_index, len } => (0..len).for_each(|k| res[new_index + k] = own[old_index + k]),
            DiffOp::Replace { old_index, old_len, new_index, new_len } =>
                (0..new_len).for_each(|k| res[new_index + k] = own[old_index + (k * old_len / new_len).min(old_len - 1)]),
            DiffOp::Insert { old_index, new_index, new_len } =>
                (0..new_len).for_each(|k| res[new_index + k] = own[old_index.saturating_sub(1).min(own.len() - 1)]),
            DiffOp::Delete { .. } => {}
        }
    }
    res
}

/// فقرات النص المعدّل (سطر لكل فقرة) مع توقيت كل منها، والمقاطع الزمنية بالنص المعدّل.
pub fn retime(segs: &[Seg], text: &str) -> (Vec<Para>, Vec<Seg>) {
    let blocks: Vec<Vec<&str>> = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|b| !b.is_empty()).collect();
    let tok: Vec<&str> = blocks.concat();
    let own = owners(segs, &tok);
    let (mut paras, mut k) = (vec![], 0);
    for b in &blocks {
        paras.push(para(segs.get(own[k]).map_or(0.0, |s| s.start), b));
        k += b.len();
    }
    let mut out: Vec<Seg> = segs.iter().map(|s| Seg { text: String::new(), ..s.clone() }).collect();
    for (w, &i) in tok.iter().zip(&own) {
        if let Some(s) = out.get_mut(i) {
            if !s.text.is_empty() { s.text.push(' ') }
            s.text.push_str(w);
        }
    }
    out.retain(|s| !s.text.is_empty());
    (paras, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn segs() -> Vec<Seg> {
        [(0.0, 5.0, "أفتح الـ terminal وكتب git commit، وبعدين سوي push."), (5.2, 9.0, "I think we should start، وبعدها نشوف وش يصير؟"), (15.0, 20.0, "Good morning everyone. Today we start.")]
            .iter().map(|&(start, end, t)| Seg { start, end, text: t.into() }).collect()
    }
    #[test]
    fn split_and_direction() {
        let p = paragraphs(&segs());
        assert_eq!(p.len(), 2);
        assert!(p[0].rtl && !p[1].rtl && p[1].start == 15.0);
        assert!(is_rtl("I think we should start with the design first، وبعدها نشوف وش يصير"));
    }
    #[test]
    fn edits_keep_time() {
        let s = segs();
        let t = paragraphs(&s).iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("\n");
        assert_eq!(retime(&s, &t).1, s);
        let (p, e) = retime(&s, &t.replace("terminal", "Terminal الجديد").replace("Good morning ", ""));
        assert_eq!(p[1].start, 15.0);
        assert!(e[0].text.contains("Terminal الجديد") && e[1] == s[1] && e[2].text.starts_with("everyone."));
        assert!(retime(&s, "").0.is_empty() && retime(&[], "كلمة").0.len() == 1);
    }
}
