//! 교독문: 교회가 가진 교독문 파일을 한 번 가져오면 번호 · 제목 · 본문으로 찾아 순서에 넣는다.
//! (예배송출의 교독문 가져오기 방식을 참고해 새로 씀. 교독문 본문은 저작권이 있어 프로그램에는 넣지 않는다.)
//!
//! 글 파일(.txt, UTF-8 또는 EUC-KR):
//! ```text
//! 1. 제목            ← 'N. 제목' · 'N번 제목' · '[N] 제목' 줄에서 새 교독문
//! 첫 줄              ← 한 줄씩 인도자 · 회중이 번갈아 읽는다 (줄 앞에 '인도자:' 처럼 쓰면 쓴 대로)
//! 둘째 줄
//! (다같이)           ← 이 줄 뒤는 다 같이 읽는다
//! 마지막 줄
//! ```
//! JSON: `[{ "num": 1, "title": "…", "text": "…" }]` 또는 `{ "1": { "title": "…", "text": "…" } }`
//! 저장: 자료 폴더 `readings.json` (같은 번호는 새 파일이 덮는다).

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub title: String,
    pub text: String,
}

pub type Book = BTreeMap<u32, Reading>;

pub const FILE: &str = "readings.json";

static HEAD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*(?:교독문\s*)?(?:\[\s*(\d{1,3})\s*\]|(\d{1,3})\s*(?:\.|번\.?|\)))\s*(.*)$").unwrap());
static TOGETHER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*[(\[（]?\s*다\s*같\s*이\s*[)\]）]?\s*[:.]?\s*$").unwrap());
static ROLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*(인도자|사회자|집례자|리더|회중|성도|다\s?같이|함께|모두|일동)\s*[:：]").unwrap());

fn tidy(s: &str) -> String {
    s.replace("&nbsp;", " ").replace("&#160;", " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn make(title: &str, body: &str) -> Option<Reading> {
    let lines: Vec<String> = body.lines().map(tidy).filter(|l| !l.is_empty()).collect();
    let first = lines.first()?.clone();
    let title = tidy(title);
    Some(Reading { title: cut(if title.is_empty() { &first } else { &title }, 80), text: cut(&lines.join("\n"), 12_000) })
}

fn parse_text(text: &str) -> Book {
    let mut out = Book::new();
    let mut cur: Option<(u32, String, String)> = None;
    let mut push = |c: Option<(u32, String, String)>| {
        if let Some((n, t, b)) = c {
            if let Some(r) = make(&t, &b) {
                out.insert(n, r);
            }
        }
    };
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = tidy(raw);
        if let Some(m) = HEAD.captures(&line) {
            let n: u32 = m.get(1).or(m.get(2)).and_then(|x| x.as_str().parse().ok()).unwrap_or(0);
            let rest = m.get(3).map_or("", |x| x.as_str());
            // "3.16 …" 처럼 점 뒤에 바로 숫자가 오는 줄과 긴 문장은 머리 줄이 아니다
            if n >= 1 && !rest.starts_with(|c: char| c.is_ascii_digit()) && rest.chars().count() <= 40 {
                push(cur.take());
                cur = Some((n, rest.to_string(), String::new()));
                continue;
            }
        }
        if let Some(c) = &mut cur {
            c.2.push_str(&line);
            c.2.push('\n');
        }
    }
    push(cur.take());
    out
}

fn parse_json(v: &Value) -> Book {
    let mut out = Book::new();
    let mut add = |n: Option<u64>, r: &Value| {
        let Some(n) = n.filter(|n| (1..=999).contains(n)) else { return };
        let body = ["text", "body", "lyrics"].iter().find_map(|k| r[*k].as_str()).unwrap_or("");
        if let Some(x) = make(r["title"].as_str().unwrap_or(""), body) {
            out.insert(n as u32, x);
        }
    };
    let num = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()));
    match v {
        Value::Array(a) => a.iter().for_each(|r| add(num(&r["num"]).or_else(|| num(&r["number"])), r)),
        Value::Object(o) => o.iter().for_each(|(k, r)| add(k.trim().parse().ok(), r)),
        _ => {}
    }
    out
}

/// 파일 내용 → 교독문들. UTF-8 이 아니면 EUC-KR(CP949) 로 읽는다
pub fn parse(bytes: &[u8]) -> Book {
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    };
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with('{') || t.starts_with("[{") || t.starts_with("[\n") || t.starts_with("[\r") {
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            return parse_json(&v);
        }
    }
    parse_text(&text)
}

pub fn load(dir: &Path) -> Book {
    std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| parse_json(&v)).unwrap_or_default()
}

fn save(dir: &Path, book: &Book) -> std::io::Result<()> {
    let v: serde_json::Map<String, Value> = book.iter().map(|(n, r)| (n.to_string(), json!({ "title": r.title, "text": r.text }))).collect();
    let tmp = dir.join("readings.json.tmp");
    std::fs::write(&tmp, serde_json::to_string(&Value::Object(v))?)?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// 파일을 가져와 합친다 → (읽은 수, 전체 수)
pub fn import(dir: &Path, file: &Path) -> Result<(usize, usize), String> {
    use crate::i18n::{tr, tr_args};
    let size = std::fs::metadata(file).map_err(|e| tr_args("파일을 읽지 못했습니다: {1}", &[&e]))?.len();
    if size > 8 * 1024 * 1024 {
        return Err(tr("파일이 너무 큽니다 (8MB 까지)."));
    }
    let bytes = std::fs::read(file).map_err(|e| tr_args("파일을 읽지 못했습니다: {1}", &[&e]))?;
    let found = parse(&bytes);
    if found.is_empty() {
        return Err(tr("교독문을 찾지 못했습니다. '1. 제목' 줄 아래에 본문이 있는 글 파일인지 확인하세요."));
    }
    let mut book = load(dir);
    let n = found.len();
    book.extend(found);
    save(dir, &book).map_err(|e| tr_args("저장하지 못했습니다: {1}", &[&e]))?;
    Ok((n, book.len()))
}

pub fn clear(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
}

/// 번호("13" · "13번" · "교독문 13") 또는 제목 · 본문 낱말(띄어쓰기 무시). 빈 글이면 전부 번호 차례
pub fn search(book: &Book, q: &str) -> Vec<u32> {
    let q = q.trim();
    if q.is_empty() {
        return book.keys().copied().collect();
    }
    let digits = q.trim_start_matches("교독문").trim().trim_end_matches('번').trim();
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        return digits.parse().ok().filter(|n| book.contains_key(n)).into_iter().collect();
    }
    let k = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
    let q = k(q);
    let (title, rest): (Vec<_>, Vec<_>) = book.iter().partition(|(_, r)| k(&r.title).contains(&q));
    title.into_iter().map(|x| *x.0).chain(rest.into_iter().filter(|(_, r)| k(&r.text).contains(&q)).map(|x| *x.0)).collect()
}

/// 공지 글 본문: 두 줄씩 한 장, 줄마다 읽는 사람을 붙인다 (출력은 회중 · 다같이 줄을 굵게 — slides.rs role_text)
pub fn body(r: &Reading) -> String {
    let mut parts: Vec<Vec<&str>> = vec![vec![]];
    for l in r.text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if TOGETHER.is_match(l) {
            parts.push(vec![]);
        } else {
            parts.last_mut().unwrap().push(l);
        }
    }
    let mut slides = vec![];
    for (pi, lines) in parts.iter().enumerate() {
        let tagged: Vec<String> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if ROLE.is_match(l) {
                    l.to_string()
                } else {
                    format!("{}: {l}", if pi > 0 { "다같이" } else if i % 2 == 0 { "인도자" } else { "회중" })
                }
            })
            .collect();
        slides.extend(tagged.chunks(2).map(|c| c.join("\n")));
    }
    slides.join("\n---\n")
}

/// 큐시트에 넣을 공지 순서
pub fn item(n: u32, r: &Reading) -> Value {
    let mut it = crate::core::new_item("text", &format!("교독문 {n} {}", r.title));
    it["body"] = json!(body(r));
    it
}

#[cfg(test)]
mod tests {
    use super::*;

    // 시험 글은 지어낸 것 (실제 교독문 본문을 넣지 않는다)
    const SAMPLE: &str = "\u{feff}1. 감사의 노래\n첫째 줄입니다\n둘째 줄입니다\n셋째 줄입니다\n(다같이)\n함께 읽는 줄입니다\n\n[2] 새 아침\n인도자: 아침이 밝았습니다\n회중: 기뻐합니다\n3번 3.5 처럼 숫자\n";

    #[test]
    fn text_json_and_euckr() {
        let b = parse(SAMPLE.as_bytes());
        assert_eq!(b.keys().copied().collect::<Vec<_>>(), vec![1, 2], "점 뒤 숫자 줄은 본문");
        assert_eq!(b[&1].title, "감사의 노래");
        assert_eq!(body(&b[&1]), "인도자: 첫째 줄입니다\n회중: 둘째 줄입니다\n---\n인도자: 셋째 줄입니다\n---\n다같이: 함께 읽는 줄입니다");
        let b2 = parse(b"1. t\n3.16 is a verse line\n");
        assert_eq!(b2[&1].text, "3.16 is a verse line", "점 뒤 숫자는 머리 줄이 아니다");
        let j = parse(r#"[{"num": 7, "title": "일곱", "text": "한 줄"}]"#.as_bytes());
        assert_eq!(j[&7].title, "일곱");
        assert_eq!(parse(r#"{"8": {"body": "여덟 줄"}}"#.as_bytes())[&8].title, "여덟 줄");
        let kr = encoding_rs::EUC_KR.encode("5. 옛 파일\n본문 줄\n").0;
        assert_eq!(parse(&kr)[&5].title, "옛 파일");
        assert!(parse("제목 줄이 없는 글".as_bytes()).is_empty());
    }

    #[test]
    fn import_search_item() {
        let dir = std::env::temp_dir().join(format!("wp-readings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        clear(&dir);
        let f = dir.join("in.txt");
        std::fs::write(&f, SAMPLE).unwrap();
        assert_eq!(import(&dir, &f).unwrap(), (2, 2));
        std::fs::write(&f, "1. 새 제목\n새 본문\n9. 아홉\n본문\n").unwrap();
        assert_eq!(import(&dir, &f).unwrap(), (2, 3), "같은 번호는 덮고 나머지는 남긴다");
        let b = load(&dir);
        assert_eq!(search(&b, "교독문 1"), vec![1]);
        assert_eq!(search(&b, "9번"), vec![9]);
        assert_eq!(search(&b, "새아침"), vec![2]);
        assert_eq!(search(&b, "기뻐"), vec![2]);
        assert!(search(&b, "77").is_empty());
        assert_eq!(search(&b, "").len(), 3);
        let it = item(1, &b[&1]);
        assert_eq!((it["type"].as_str(), it["title"].as_str()), (Some("text"), Some("교독문 1 새 제목")));
        clear(&dir);
        assert!(load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
