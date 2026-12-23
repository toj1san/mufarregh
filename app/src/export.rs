//! كتابة النتائج: Word وtxt وsrt، دون استبدال أي ملف إلا بإذن صريح.
use crate::text::{clock, flow, is_rtl, is_rtl_char, Para, Seg};
use std::{fs, io::{self, Cursor, Write}, path::{Path, PathBuf}};
use zip::{write::SimpleFileOptions, ZipWriter};

fn esc(t: &str) -> String {
    let mut o = String::with_capacity(t.len() + 16);
    for c in t.chars() {
        match c {
            '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"),
            '\t' => o.push(' '),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

/// يقسم الفقرة العربية إلى مقاطع اتجاهية: الكلمات اللاتينية والأرقام المتتالية مقطع LTR واحد.
pub fn runs(t: &str) -> Vec<(String, bool)> {
    let c: Vec<char> = t.chars().collect();
    let core = |x: char| x.is_ascii_alphanumeric() || (x.is_alphanumeric() && !is_rtl_char(x));
    let mut out: Vec<(String, bool)> = vec![];
    let mut push = |s: &[char], rtl: bool| if !s.is_empty() { out.push((s.iter().collect(), rtl)) };
    let (mut i, mut from) = (0, 0);
    while i < c.len() {
        if !core(c[i]) { i += 1; continue }
        let (st, mut end, mut j) = (i, i + 1, i + 1);
        while j < c.len() {
            let x = c[j];
            if core(x) { end = j + 1 }
            else if matches!(x, '+' | '#' | '%') { end = j + 1 }
            else if x == '.' && c.get(j + 1).is_some_and(|n| matches!(n, ')' | ']')) { end = j + 1 } // (approx.)
            else if x == ',' && !(c[j - 1].is_ascii_digit() && c.get(j + 1).is_some_and(|n| n.is_ascii_digit())) { break }
            else if !matches!(x, ' ' | '.' | ',' | ':' | '/' | '\\' | '-' | '_' | '@' | '&' | '\'' | '’') { break }
            j += 1;
        }
        push(&c[from..st], true);
        push(&c[st..end], false);
        from = end;
        i = end;
    }
    push(&c[from..], true);
    out
}

struct Style { color: Option<&'static str>, half: Option<u32> }

fn run(t: &str, rtl: bool, s: &Style) -> String {
    let color = s.color.map_or(String::new(), |c| format!("<w:color w:val=\"{c}\"/>"));
    let size = s.half.map_or(String::new(), |z| format!("<w:sz w:val=\"{z}\"/><w:szCs w:val=\"{z}\"/>"));
    let r = if rtl { "<w:rtl/>" } else { "" };
    format!("<w:r><w:rPr>{color}{size}{r}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", esc(t))
}

fn paragraph(t: &str, rtl: bool, style: &str, s: Style, stamp: Option<&str>) -> String {
    let mut x = format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/><w:bidi w:val=\"{}\"/><w:jc w:val=\"start\"/></w:pPr>", rtl as u8);
    if let Some(st) = stamp {
        x += &run(st, false, &Style { color: Some("6B7574"), half: Some(20) });
        x += &run("  ", rtl, &Style { color: None, half: None });
    }
    if rtl { for (t, r) in runs(&flow(t)) { x += &run(&t, r, &s) } } else { x += &run(t, false, &s) }
    x + "</w:p>"
}

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

pub fn docx(title: &str, dur: f64, paras: &[Para], stamps: bool) -> io::Result<Vec<u8>> {
    let all = paras.first().map_or(true, |p| p.rtl);
    let mut body = paragraph(title, all || is_rtl(title), "Title", Style { color: None, half: None }, None);
    body += &paragraph(&format!("مدة المقطع: {}", clock(dur)), true, "Normal", Style { color: Some("5B6665"), half: Some(22) }, None);
    for p in paras {
        let st = stamps.then(|| format!("[{}]", clock(p.start)));
        body += &paragraph(&p.text, p.rtl, "Normal", Style { color: None, half: None }, st.as_deref());
    }
    if paras.is_empty() { body += &paragraph("لم يُعثر على كلام في هذا المقطع.", true, "Normal", Style { color: None, half: None }, None) }
    let doc = format!("{HEAD}<w:document {W}><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1247\" w:right=\"1304\" w:bottom=\"1247\" w:left=\"1304\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/><w:bidi/></w:sectPr></w:body></w:document>");
    let font = r#"<w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="Arial" w:cs="Arial"/>"#;
    let styles = format!("{HEAD}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr>{font}<w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/><w:lang w:val=\"en-US\" w:bidi=\"ar-SA\"/></w:rPr></w:rPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"200\" w:line=\"336\" w:lineRule=\"auto\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"80\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:color w:val=\"143C3A\"/><w:sz w:val=\"40\"/><w:szCs w:val=\"40\"/></w:rPr></w:style></w:styles>");
    let pk = "http://schemas.openxmlformats.org";
    let files = [
        ("[Content_Types].xml", format!("{HEAD}<Types xmlns=\"{pk}/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>")),
        ("_rels/.rels", format!("{HEAD}<Relationships xmlns=\"{pk}/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{pk}/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"{pk}/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>")),
        ("word/_rels/document.xml.rels", format!("{HEAD}<Relationships xmlns=\"{pk}/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{pk}/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>")),
        ("docProps/core.xml", format!("{HEAD}<cp:coreProperties xmlns:cp=\"{pk}/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>", esc(title))),
        ("word/styles.xml", styles),
        ("word/document.xml", doc),
    ];
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    for (n, c) in files {
        z.start_file(n, SimpleFileOptions::default()).map_err(io::Error::other)?;
        z.write_all(c.as_bytes())?;
    }
    Ok(z.finish().map_err(io::Error::other)?.into_inner())
}

/// علامات اتجاه لا تظهر، تجعل السطر يُقرأ من اليمين في البرامج التي لا تعرف اتجاهه.
fn from_right(t: &str) -> String { format!("\u{200f}\u{202b}{}\u{202c}", flow(t)) }

pub fn txt(paras: &[Para], stamps: bool) -> String {
    paras.iter().map(|p| { let t = if stamps { format!("[{}] {}", clock(p.start), p.text) } else { p.text.clone() }; if p.rtl { from_right(&t) } else { t } }).collect::<Vec<_>>().join("\r\n\r\n") + "\r\n"
}

pub fn srt(segs: &[Seg]) -> String {
    let rtl = crate::text::all_rtl(segs);
    let ts = |x: f64| { let m = (x.max(0.0) * 1000.0).round() as u64; format!("{:02}:{:02}:{:02},{:03}", m / 3600000, m / 60000 % 60, m / 1000 % 60, m % 1000) };
    segs.iter().enumerate().map(|(i, s)| {
        let t = if rtl { from_right(&s.text) } else { s.text.clone() };
        format!("{}\r\n{} --> {}\r\n{t}\r\n", i + 1, ts(s.start), ts(s.end.max(s.start + 0.2)))
    }).collect::<Vec<_>>().join("\r\n")
}

pub fn target(src: &Path, folder: Option<&Path>, fmt: &str) -> PathBuf {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    folder.unwrap_or_else(|| src.parent().unwrap_or(Path::new("."))).join(format!("{stem}.{fmt}"))
}

/// يكتب ملفًا مؤقتًا ثم ينقله. دون overwrite لا يمس ملفًا موجودًا بل يختار اسمًا جديدًا.
pub fn write(path: &Path, data: &[u8], overwrite: bool) -> io::Result<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".~mufarregh-{}-{}.tmp", std::process::id(), path.extension().unwrap_or_default().to_string_lossy()));
    let r = (|| {
        fs::write(&tmp, data)?;
        if overwrite {
            fs::rename(&tmp, path)?;
            return Ok(path.to_path_buf());
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_string();
        for n in 1.. {
            let p = if n == 1 { path.to_path_buf() } else { dir.join(format!("{stem} ({n}).{ext}")) };
            match fs::File::options().write(true).create_new(true).open(&p) { // حجز الاسم ذرّيًا
                Ok(_) => { fs::rename(&tmp, &p)?; return Ok(p) }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    })();
    if r.is_err() { let _ = fs::remove_file(&tmp); }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direction_runs() {
        let r = runs("والسعر 25% أو 1,500 ريال (approx.). راجع chapter 4، C++ و ali@test.com.");
        let l: Vec<&str> = r.iter().filter(|x| !x.1).map(|x| x.0.as_str()).collect();
        assert_eq!(l, ["25%", "1,500", "approx.", "chapter 4", "C++", "ali@test.com"]);
        assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<String>(), "والسعر 25% أو 1,500 ريال (approx.). راجع chapter 4، C++ و ali@test.com.");
    }
    #[test]
    fn one_direction() {
        let s: Vec<Seg> = ["وش رايك؟", "Let me check and call you back."].iter().enumerate().map(|(i, t)| Seg { start: i as f64 * 9.0, end: i as f64 * 9.0 + 2.0, text: t.to_string() }).collect();
        let p = crate::text::paragraphs(&s);
        assert!(p.len() == 2 && txt(&p, false).matches('\u{202b}').count() == 2 && srt(&s).matches('\u{202b}').count() == 2);
        assert!(!txt(&crate::text::paragraphs(&s[1..]), false).contains('\u{202b}'));
        let mut z = zip::ZipArchive::new(Cursor::new(docx("meeting 1", 9.0, &p, true).unwrap())).unwrap();
        let mut x = String::new();
        io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut x).unwrap();
        assert!(!x.contains("<w:bidi w:val=\"0\"/>"));
    }
    #[test]
    fn never_overwrites_silently() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ملف تجربة.txt");
        fs::write(&p, "أصل").unwrap();
        let q = write(&p, b"new", false).unwrap();
        assert_eq!(q.file_name().unwrap().to_str().unwrap(), "ملف تجربة (2).txt");
        assert_eq!(fs::read_to_string(&p).unwrap(), "أصل");
        write(&p, b"new", true).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"new");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
    }
}
