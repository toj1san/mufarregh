//! كتابة الكلمات الإنجليزية بحروف عربية كما تُلفظ: «الـ meeting» ← «الميتنق». لا ترجمة ولا تغيير للكلمات.
//! الشائع من قاموس صغير (words.txt)، وما عداه بقواعد نطق تقريبية.
use std::{borrow::Cow, collections::HashMap, sync::OnceLock};

fn dict() -> &'static HashMap<&'static str, &'static str> {
    static D: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    D.get_or_init(|| include_str!("words.txt").lines().flat_map(|l| l.split('،')).filter_map(|p| p.trim().split_once('=')).collect())
}

const NAMES: [&str; 26] = ["إيه", "بي", "سي", "دي", "إي", "إف", "جي", "إتش", "آي", "جيه", "كيه", "إل", "إم", "إن", "أو", "بي", "كيو", "آر", "إس", "تي", "يو", "في", "دبليو", "إكس", "واي", "زد"];

pub fn arabic(t: &str, on: bool) -> Cow<'_, str> {
    if !on || !t.bytes().any(|b| b.is_ascii_alphabetic()) { return t.into() }
    let latin = |c: char| c.is_ascii_alphabetic() || matches!(c, '\u{c0}'..='\u{24f}' if c != '×' && c != '÷');
    let c: Vec<char> = t.chars().collect();
    let (mut o, mut i) = (String::new(), 0);
    while i < c.len() {
        if !latin(c[i]) { o.push(if c[i] == ',' && !c.get(i + 1).is_some_and(|n| n.is_alphanumeric()) { '،' } else if c[i] == '?' { '؟' } else { c[i] }); i += 1; continue }
        let mut j = i;
        while j < c.len() && (latin(c[j]) || (matches!(c[j], '\'' | '’') && c.get(j + 1).is_some_and(|&n| latin(n)))) { j += 1 }
        let w: String = c[i..j].iter().map(|&x| if x == '’' { '\'' } else { x }).collect();
        // «الـ meeting» و«و meeting» تعودان كلمة واحدة
        if o.ends_with("ـ ") { o.truncate(o.len() - "ـ ".len()) }
        else if o.ends_with(" و ") || o == "و " { o.pop(); }
        o.push_str(&word(&w));
        i = j;
    }
    o.into()
}

fn word(w: &str) -> String {
    let l = w.to_lowercase();
    if let Some(a) = dict().get(l.as_str()) { return a.to_string() }
    let n = w.chars().count();
    if (2..=5).contains(&n) && w.bytes().all(|b| b.is_ascii_uppercase()) || n == 1 && w.is_ascii() {
        return l.bytes().map(|b| NAMES[(b - b'a') as usize]).collect::<Vec<_>>().join(" ");
    }
    // جمع أو ملكية أو ماضٍ أو -ing لكلمة معروفة
    for (end, add) in [("'s", "ز"), ("ings", "نقز"), ("ing", "نق"), ("es", "ز"), ("s", "ز"), ("ed", "د"), ("ers", "رز"), ("er", "ر"), ("ly", "لي")] {
        if let Some(b) = l.strip_suffix(end).filter(|b| b.len() >= 3) {
            let e = format!("{b}e");
            if let Some(a) = dict().get(b).or_else(|| dict().get(e.as_str())) {
                let add = if add == "ز" && b.ends_with(['p', 't', 'k', 'f', 'c']) { "س" } else { add };
                let a = if add.starts_with('ن') { format!("{a}ي") } else { a.to_string() };
                return a + add;
            }
        }
    }
    rules(&l)
}

fn rules(w: &str) -> String {
    let w: Vec<char> = w.chars().filter(|c| *c != '\'').map(plain).collect();
    let s: String = w.iter().collect();
    let vowel = |c: Option<&char>| c.is_some_and(|c| "aeiou".contains(*c));
    let mut o = String::new();
    let mut i = 0;
    const PAIRS: [(&str, &str); 34] = [("tion", "شن"), ("sion", "جن"), ("ture", "تشر"), ("ight", "ايت"), ("ough", "و"), ("tch", "تش"), ("sch", "سك"), ("igh", "اي"), ("ch", "تش"), ("sh", "ش"), ("ph", "ف"), ("th", "ث"), ("gh", ""), ("ck", "ك"), ("qu", "كو"), ("wh", "و"), ("kn", "ن"), ("wr", "ر"), ("ee", "ي"), ("ea", "ي"), ("oo", "و"), ("ou", "او"), ("ow", "او"), ("oa", "و"), ("ai", "ي"), ("ay", "ي"), ("ey", "ي"), ("ei", "ي"), ("ie", "ي"), ("au", "و"), ("aw", "و"), ("oi", "وي"), ("oy", "وي"), ("ew", "يو")];
    while i < w.len() {
        let rest = &s[i..]; // كل الحروف صارت ASCII
        let start = i == 0;
        if let Some((k, a)) = PAIRS.iter().find(|p| rest.starts_with(p.0) && !(matches!(p.0, "kn" | "wr") && !start) && !(p.0 == "gh" && start)) {
            if start && a.starts_with(['ي', 'و']) && vowel(w.first()) { o.push_str(if a.starts_with('ي') { "إ" } else { "أ" }) }
            o.push_str(a);
            i += k.len();
            continue;
        }
        let (c, n) = (w[i], w.get(i + 1));
        let soft = n.is_some_and(|n| "eiy".contains(*n));
        let last = i + 1 == w.len();
        // حرف علة + ساكن + e صامتة في آخر الكلمة
        let magic = w.len() == i + 3 && w[i + 2] == 'e' && !vowel(n);
        o.push_str(match c {
            'a' if start => if magic { "إي" } else { "أ" },
            'a' if magic => "ي",
            'a' => "ا",
            'e' if start => "إ",
            'e' if last => if w.len() <= 3 { "ي" } else { "" },
            'e' if magic => "ي",
            'e' => "",
            'i' if start => if magic { "آي" } else { "إ" },
            'i' if magic => "اي",
            'i' => "ي",
            'o' if start => "أو",
            'o' => "و",
            'u' if start => if magic { "يو" } else { "أ" },
            'u' if magic => "يو",
            'u' => "ا",
            'y' if start => "ي",
            'y' => "ي",
            'b' | 'p' => "ب",
            'c' if soft => "س",
            'c' | 'k' | 'q' => "ك",
            'd' => "د",
            'f' | 'v' => "ف",
            'g' if n == Some(&'e') => "ج",
            'g' => "ق",
            'h' => "ه",
            'j' => "ج",
            'l' => "ل",
            'm' => "م",
            'n' => "ن",
            'r' => "ر",
            's' => "س",
            't' => "ت",
            'w' => "و",
            'x' => "كس",
            'z' => "ز",
            _ => "",
        });
        i += if n == Some(&c) && !vowel(Some(&c)) { 2 } else { 1 };
    }
    o
}

fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a', 'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e', 'ì'..='ï' | 'ī' | 'ı' => 'i', 'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u', 'ç' | 'ć' | 'č' => 'c', 'ñ' | 'ń' | 'ň' => 'n', 'ś' | 'š' | 'ß' | 'ş' => 's', 'ž' | 'ź' | 'ż' => 'z', 'ý' | 'ÿ' => 'y', 'ł' => 'l', 'ř' => 'r', 'ğ' => 'g',
        c if c.is_ascii() => c, _ => 'a',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spells() {
        let a = |t| arabic(t, true).into_owned();
        assert_eq!(a("افتح الـ terminal واكتب git commit، وبعدين سوي push على الـ branch حقك."), "افتح الترمينال واكتب قت كوميت، وبعدين سوي بوش على البرانش حقك.");
        assert_eq!(a("سجّل بالـ password و chapter 3 والـ PDF"), "سجّل بالباسورد وتشابتر 3 والبي دي إف");
        assert_eq!(a("let me check, okay?"), "ليت مي تشيك، أوكي؟");
        assert_eq!(a("كلام عربي 3.5"), "كلام عربي 3.5");
        assert_eq!(arabic("الـ email", false), "الـ email");
        assert!(dict().len() > 300 && dict().values().all(|v| !v.is_empty() && !v.bytes().any(|b| b.is_ascii_alphabetic())));
        for w in ["café", "strengths", "Straße", "xyz", "o'clock", "łódź", "naïve"] { assert!(!a(w).chars().any(|c| c.is_ascii_alphabetic())); }
    }
}
