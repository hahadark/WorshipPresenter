//! PPT 찬양 → 텍스트 찬양 일괄 변환 (파일 → PPT 찬양 가져오기).
//! 원본 PPT 는 읽기만 한다. 흐름: `collect`(파일 모으기) → `read`(슬라이드 글) → `plan`(자동 정리) →
//! `judge`(라이브러리와 겹침) → `import` → 필요하면 `undo`.
//! PPTX 읽기는 이미 있는 `pptx`(zip · roxmltree) 를 쓴다.

use crate::settings::Settings;
use crate::textnorm::squash;
use anyhow::Result;
use once_cell::sync::Lazy;
use regex::Regex;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 한 번에 가져올 수 있는 파일 수 (실수로 드라이브 전체를 고르는 것을 막는다)
pub const MAX_FILES: usize = 2000;
const EXTS: [&str; 3] = ["pptx", "ppsx", "pps"];

#[derive(Clone, Debug, PartialEq)]
pub struct Opts {
    pub drop_title: bool,
    pub drop_pageno: bool,
    pub credit: bool,
    pub drop_empty: bool,
    pub dedupe: bool,
    /// 한 장의 줄 수 (0 = PPT 그대로)
    pub lines: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { drop_title: true, drop_pageno: true, credit: true, drop_empty: true, dedupe: false, lines: 0 }
    }
}

/// 읽은 파일 하나
#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    /// 슬라이드마다 글 (읽지 못하면 비고 error 에 까닭)
    pub slides: Vec<String>,
    pub error: String,
}

/// 원본의 한 줄
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    /// 가져오지 않는 줄
    pub dropped: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub lines: Vec<Line>,
    /// 이름표 ("후렴" 등, 없으면 "")
    pub label: String,
    /// 가져올 가사 (비면 이 장은 가져오지 않음)
    pub out: String,
    /// 가져오지 않는 까닭
    pub why: &'static str,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub title: String,
    /// 제목을 어디서 뽑았는가: "file" · "first"(첫 줄)
    pub title_from: &'static str,
    /// 파일 이름의 (G) 같은 조
    pub key: String,
    pub pages: Vec<Page>,
    pub credit: String,
}

impl Plan {
    /// 가져올 장 수
    pub fn count(&self) -> usize {
        self.chunks().len()
    }

    /// 줄 수 옵션까지 거친 (이름표, 글) 묶음
    fn chunks(&self) -> Vec<(String, String)> {
        self.pages.iter().filter(|p| !p.out.trim().is_empty()).map(|p| (p.label.clone(), p.out.trim().to_string())).collect()
    }

    /// 저장할 가사와 부를 순서
    pub fn lyrics(&self, o: &Opts) -> (String, String) {
        let mut chunks: Vec<(String, String)> = vec![];
        for (label, text) in self.chunks() {
            if o.lines == 0 {
                chunks.push((label, text));
                continue;
            }
            let ls: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            for (i, c) in ls.chunks(o.lines).enumerate() {
                chunks.push((if i == 0 { label.clone() } else { String::new() }, c.join("\n")));
            }
        }
        if o.dedupe {
            if let Some(r) = dedupe(&chunks) {
                return r;
            }
        }
        let text = chunks.iter().map(|(l, t)| if l.is_empty() { t.clone() } else { format!("[{l}]\n{t}") }).collect::<Vec<_>>().join("\n\n");
        (text, String::new())
    }
}

/// 똑같은 장이 두 번 넘게 나오면 한 번만 두고 부를 순서를 만든다. 반복이 없으면 None
fn dedupe(chunks: &[(String, String)]) -> Option<(String, String)> {
    let keys: Vec<String> = chunks.iter().map(|c| squash(&c.1)).collect();
    let uniq: HashSet<&String> = keys.iter().collect();
    if uniq.len() == keys.len() {
        return None;
    }
    let mut kept: Vec<(String, String, String)> = vec![]; // (열쇠, 이름, 글)
    let mut order = vec![];
    let (mut verse, mut chorus) = (0, 0);
    for (i, (label, text)) in chunks.iter().enumerate() {
        let name = match kept.iter().find(|k| k.0 == keys[i]) {
            Some(k) => k.1.clone(),
            None => {
                let mut name = label.clone();
                if name.is_empty() || kept.iter().any(|k| k.1 == name) {
                    if keys.iter().filter(|k| **k == keys[i]).count() > 1 {
                        chorus += 1;
                        name = if chorus == 1 { "후렴".into() } else { format!("후렴{chorus}") };
                    } else {
                        verse += 1;
                        name = format!("{verse}절");
                    }
                }
                kept.push((keys[i].clone(), name.clone(), text.clone()));
                name
            }
        };
        order.push(name);
    }
    let lyrics = kept.iter().map(|(_, n, t)| format!("[{n}]\n{t}")).collect::<Vec<_>>().join("\n\n");
    Some((lyrics, order.join(" ")))
}

// ---------------- 파일 모으기 · 읽기 ----------------

fn is_ppt(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // '~$' 는 PowerPoint 가 열어 둔 파일의 임시 짝
    !name.starts_with("~$") && p.extension().is_some_and(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= MAX_FILES {
            return;
        }
        let Ok(ty) = e.file_type() else { continue };
        let p = e.path();
        if ty.is_dir() {
            if depth < 8 {
                walk(&p, depth + 1, out);
            }
        } else if is_ppt(&p) {
            out.push(p);
        }
    }
}

/// 고른 파일 · 폴더(하위 포함)에서 PPT 만
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![];
    for p in paths {
        if p.is_dir() {
            walk(p, 0, &mut out);
        } else if is_ppt(p) && out.len() < MAX_FILES {
            out.push(p.clone());
        }
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

pub fn read(path: &Path) -> Source {
    // 깨진 파일 하나가 묶음 전체를 멈추지 않게
    let r = std::panic::catch_unwind(|| crate::songimport::power_point_texts(path));
    let (slides, error) = match r {
        Ok(Ok(s)) => (s, String::new()),
        Ok(Err(e)) => (vec![], e),
        Err(_) => (vec![], crate::i18n::tr("파일을 읽지 못했습니다.").to_string()),
    };
    Source { path: path.to_path_buf(), slides, error }
}

// ---------------- 자동 정리 ----------------

macro_rules! re {
    ($s:expr) => {{
        static R: Lazy<Regex> = Lazy::new(|| Regex::new($s).unwrap());
        &*R
    }};
}

fn is_pageno(l: &str) -> bool {
    re!(r"^\s*[-–—\[(<]?\s*\d{1,3}\s*(?:/\s*\d{1,3})?\s*[-–—\])>]?\s*$").is_match(l)
}

fn is_credit(l: &str) -> bool {
    re!(r"(?i)©|ⓒ|\(c\)\s*\d{4}|copyright|\bccli\b|저작권|all rights reserved|^\s*(?:작사|작곡|작사\s*[·/,]\s*작곡|words|music)\s*[:：·/]").is_match(l)
}

/// 파일 이름 → (제목, 조, 이름이 쓸 만한가)
pub fn title_from_name(path: &Path) -> (String, String, bool) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let stem = unicode_normalization::UnicodeNormalization::nfc(stem.chars()).collect::<String>();
    let mut t = re!(r"^\s*\d{1,4}\s*(?:장\s*)?[._\-)\]]\s*").replace(&stem, "").to_string();
    let mut key = String::new();
    if let Some(m) = re!(r"\s*[(\[]\s*([A-G][#b♯♭]?m?)\s*(?:조|코드|key)?\s*[)\]]").captures(&t) {
        key = m[1].to_string();
        t = t.replacen(&m[0], "", 1);
    }
    let t = re!(r"[_\- ]+(?:\d\s*부|ppt|PPT|악보|가사|자막|최종|수정|복사본)(?:\s*\(\d+\))?$").replace(&t, "").to_string();
    let t = re!(r"\s*\(\d+\)$").replace(&t, "").replace('_', " ").trim().to_string();
    let junk = t.is_empty() || re!(r"(?i)^(?:무제|제목\s*없음|새\s*(?:microsoft\s*)?(?:powerpoint\s*)?(?:프레젠테이션)?|프레젠테이션|presentation|슬라이드|slide|찬양|새\s*폴더)?\s*\d*$").is_match(&t);
    (t, key, !junk)
}

/// 슬라이드 글 → 가져올 모양
pub fn plan(src: &Source, o: &Opts) -> Plan {
    let (mut title, key, usable) = title_from_name(&src.path);
    let slides: Vec<Vec<String>> = src.slides.iter().map(|s| s.replace(['\r', '\u{b}'], "\n").lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).collect();
    let mut title_from = "file";
    if !usable {
        // 첫 가사 줄을 제목으로
        if let Some(l) = slides.iter().flatten().find(|l| !is_pageno(l) && !is_credit(l) && crate::lyricsclean::label_of(l).is_none()) {
            title = l.chars().take(40).collect();
            title_from = "first";
        }
    }
    let tkey = squash(&title);
    let mut credits: Vec<String> = vec![];
    let mut pages: Vec<Page> = vec![];
    // 제목 줄이 몇 장에 나오는가 (한 장뿐이고 첫 장도 아니면 가사일 수 있어 남긴다)
    let title_hits = slides.iter().filter(|s| s.iter().any(|l| squash(l) == tkey)).count();
    for (i, ls) in slides.iter().enumerate() {
        let mut page = Page::default();
        // 첫 장이 제목뿐이거나 제목 + 팀 · 지은이 이름이면 제목 장 (가사가 함께 있으면 아니다)
        let title_page = o.drop_title && i == 0 && slides.len() > 1 && !tkey.is_empty() && title_from == "file" && ls.len() <= 3 && ls.first().is_some_and(|l| squash(l) == tkey) && ls.iter().skip(1).all(|l| is_credit(l) || re!(r"(?i)교회|찬양팀|찬양대|성가대|워십|작사|작곡|편곡|key|\d\s*장$").is_match(l));
        let mut out: Vec<String> = vec![];
        for (j, l) in ls.iter().enumerate() {
            let mut text = l.clone();
            let mut dropped = false;
            if title_page {
                dropped = true;
            } else if o.drop_pageno && is_pageno(l) {
                dropped = true;
            } else if o.credit && is_credit(l) {
                dropped = true;
                if !credits.iter().any(|c| c == l) {
                    credits.push(l.clone());
                }
            } else if o.drop_title && title_from == "file" && !tkey.is_empty() && squash(l) == tkey && j == 0 && title_hits >= 2 && (ls.len() > 1 || o.drop_empty) {
                dropped = true;
            } else if let Some(lb) = crate::lyricsclean::label_of(l) {
                page.label = lb;
                dropped = true;
            } else if let Some(m) = re!(r"^\s*[(\[]\s*(후렴|[1-9]\s*절|브릿지|브리지|엔딩|전주)\s*[)\]]\s*(.+)$").captures(l) {
                page.label = m[1].replace(' ', "");
                text = m[2].to_string();
            }
            page.lines.push(Line { text: l.clone(), dropped });
            if !dropped {
                out.push(text);
            }
        }
        page.out = out.join("\n");
        if page.out.is_empty() {
            page.why = if title_page { "제목 장" } else { "빈 장" };
        }
        pages.push(page);
    }
    // 빈 장을 남기라고 하면 앞 장과 사이를 띄울 것이 없으므로 가사에는 어차피 들어가지 않는다 — 제목만 있는 장은 제목을 남긴다
    if !o.drop_empty {
        for p in pages.iter_mut().filter(|p| p.why == "빈 장" && !p.lines.is_empty()) {
            p.out = p.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
            p.lines.iter_mut().for_each(|l| l.dropped = false);
            p.why = "";
        }
    }
    Plan { title, title_from, key, pages, credit: credits.join(" / ") }
}

/// 빠진 줄을 다시 남기기 / 남긴 줄 빼기 — 그 장의 가사를 다시 만든다
pub fn toggle_line(page: &mut Page, i: usize) {
    if let Some(l) = page.lines.get_mut(i) {
        l.dropped = !l.dropped;
        page.out = page.lines.iter().filter(|l| !l.dropped).map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
        page.why = if page.out.is_empty() { "빈 장" } else { "" };
    }
}

// ---------------- 겹침 ----------------

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    New,
    /// 같은 곡 (가사가 거의 같다) — (비슷한 정도 %, 있는 곡 제목)
    Same(u8, String),
    /// 제목만 같다
    TitleOnly(u8),
    /// 글이 없는 PPT (악보 그림)
    NoText,
    Error(String),
}

impl Status {
    pub fn importable(&self) -> bool {
        !matches!(self, Status::NoText | Status::Error(_))
    }
    /// 처음에 고른 상태: 같은 곡은 건너뛰기
    pub fn default_take(&self) -> bool {
        matches!(self, Status::New | Status::TitleOnly(_))
    }
}

fn bigrams(s: &str) -> Vec<(char, char)> {
    let mut v: Vec<char> = vec![];
    for line in s.lines() {
        if crate::lyricsclean::label_of(line).is_some() {
            continue;
        }
        v.extend(squash(&crate::songs::strip_chords(line)).chars().filter(|c| c.is_alphanumeric()));
    }
    let mut g: Vec<(char, char)> = v.windows(2).map(|w| (w[0], w[1])).collect();
    g.sort_unstable();
    g.dedup();
    g
}

fn dice(a: &[(char, char)], b: &[(char, char)]) -> u8 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let (mut i, mut j, mut n) = (0, 0, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    ((200 * n + (a.len() + b.len()) / 2) / (a.len() + b.len())) as u8
}

/// 가사 비슷한 정도 (%)
pub fn similarity(a: &str, b: &str) -> u8 {
    dice(&bigrams(a), &bigrams(b))
}

const SAME: u8 = 80;

/// 라이브러리의 곡 (겹침 비교용, 한 번 읽어 둔다)
pub struct Library(Vec<(String, String, Vec<(char, char)>)>);

impl Library {
    pub fn load(db: &Connection) -> Library {
        let rows = db
            .prepare("SELECT title, lyrics FROM Songs")
            .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map(|it| it.flatten().collect::<Vec<_>>()))
            .unwrap_or_default();
        Library(rows.into_iter().map(|(t, l)| (t.clone(), squash(&t), bigrams(&l))).collect())
    }

    fn add(&mut self, title: &str, lyrics: &str) {
        self.0.push((title.to_string(), squash(title), bigrams(lyrics)));
    }

    fn judge(&self, title: &str, lyrics: &str) -> Status {
        let g = bigrams(lyrics);
        let t = squash(title);
        let mut best: Option<(u8, &str)> = None;
        let mut title_sim: Option<u8> = None;
        for (name, key, other) in &self.0 {
            let s = dice(&g, other);
            if s >= SAME && best.is_none_or(|b| s > b.0) {
                best = Some((s, name));
            }
            if *key == t {
                title_sim = Some(title_sim.unwrap_or(0).max(s));
            }
        }
        match (best, title_sim) {
            (Some((s, n)), _) => Status::Same(s, n.to_string()),
            (None, Some(s)) => Status::TitleOnly(s),
            (None, None) => Status::New,
        }
    }
}

/// 목록의 상태. 앞에 나온 파일과 같은 곡이면 '같은 곡' 이 된다
pub fn judge(lib: Library, items: &[(&Source, &Plan)], o: &Opts) -> Vec<Status> {
    let mut lib = lib;
    items
        .iter()
        .map(|(src, p)| {
            if !src.error.is_empty() {
                return Status::Error(src.error.clone());
            }
            let (lyrics, _) = p.lyrics(o);
            if lyrics.trim().is_empty() {
                return Status::NoText;
            }
            let s = lib.judge(&p.title, &lyrics);
            if s.default_take() {
                lib.add(&p.title, &lyrics);
            }
            s
        })
        .collect()
}

// ---------------- 가져오기 · 되돌리기 ----------------

const LAST: &str = "pptImportLast";

/// 고른 곡을 저장하고, 한 번에 되돌릴 수 있게 번호를 적어 둔다. 반환: 저장한 곡 수
pub fn import(db: &Connection, st: &mut Settings, plans: &[&Plan], o: &Opts) -> Result<usize> {
    let tx = db.unchecked_transaction()?;
    let mut saved: Vec<Value> = vec![];
    for p in plans {
        let (lyrics, arrangement) = p.lyrics(o);
        if lyrics.trim().is_empty() || p.title.trim().is_empty() {
            continue;
        }
        let s = crate::songs::save_song(db, &json!({ "title": p.title, "lyrics": lyrics, "arrangement": arrangement, "credit": p.credit, "key": p.key, "meter": "", "bpm": "", "arrangements": [] }))?;
        saved.push(json!({ "id": s["id"], "updatedAt": s["updatedAt"] }));
    }
    tx.commit()?;
    let n = saved.len();
    if n > 0 {
        st.update(|d| d[LAST] = json!({ "songs": saved }));
    }
    Ok(n)
}

/// 되돌릴 수 있는 곡 수
pub fn undoable(st: &Settings) -> usize {
    st.get()[LAST]["songs"].as_array().map(|a| a.len()).unwrap_or(0)
}

/// 마지막으로 가져온 묶음 지우기. 그 뒤에 고친 곡은 남긴다. 반환: (지운 수, 남긴 수)
pub fn undo(db: &Connection, st: &mut Settings) -> Result<(usize, usize)> {
    let list = st.get()[LAST]["songs"].as_array().cloned().unwrap_or_default();
    let (mut gone, mut kept) = (0, 0);
    for x in &list {
        let id = x["id"].as_str().unwrap_or("");
        match crate::songs::get_song(db, id) {
            Some(s) if s["updatedAt"] == x["updatedAt"] => {
                crate::songs::delete_song(db, id)?;
                gone += 1;
            }
            Some(_) => kept += 1,
            None => {}
        }
    }
    st.update(|d| d[LAST] = Value::Null);
    Ok((gone, kept))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn src(name: &str, slides: &[&str]) -> Source {
        Source { path: PathBuf::from(name), slides: slides.iter().map(|s| s.to_string()).collect(), error: String::new() }
    }

    #[test]
    fn names() {
        let t = |n: &str| title_from_name(Path::new(n));
        assert_eq!(t("01_새 아침의 노래.pptx"), ("새 아침의 노래".into(), "".into(), true));
        assert_eq!(t("은혜의 강가에서(G).pptx"), ("은혜의 강가에서".into(), "G".into(), true));
        assert_eq!(t("감사의 제단_2부.pptx").0, "감사의 제단");
        assert!(!t("무제1.pptx").2);
        assert!(!t("프레젠테이션 (2).pptx").2);
    }

    #[test]
    fn cleanup_follows_mockup() {
        let s = src(
            "은혜의 강가에서(G).pptx",
            &["은혜의 강가에서\n○○교회 찬양팀", "은혜의 강가에서\n잔잔한 물가로 나를 이끄사\n지친 내 마음 쉬게 하시네\n1/6", "은혜의 강가에서\n(후렴) 은혜의 강이 흐르네\n내 안에 넘쳐 흐르네\n© 2020 홍길동. 허락받고 사용", "", "- 5 -"],
        );
        let o = Opts::default();
        let p = plan(&s, &o);
        assert_eq!((p.title.as_str(), p.key.as_str(), p.count()), ("은혜의 강가에서", "G", 2));
        assert_eq!(p.pages[0].why, "제목 장");
        assert_eq!(p.credit, "© 2020 홍길동. 허락받고 사용");
        assert_eq!(p.lyrics(&o).0, "잔잔한 물가로 나를 이끄사\n지친 내 마음 쉬게 하시네\n\n[후렴]\n은혜의 강이 흐르네\n내 안에 넘쳐 흐르네");
        // 옵션을 끄면 남는다
        let off = Opts { drop_title: false, drop_pageno: false, credit: false, ..Opts::default() };
        let q = plan(&s, &off);
        assert!(q.lyrics(&off).0.contains("1/6") && q.lyrics(&off).0.contains("©") && q.lyrics(&off).0.contains("○○교회"));
        // 빠진 줄 남기기
        let mut p = p;
        toggle_line(&mut p.pages[1], 0);
        assert!(p.pages[1].out.starts_with("은혜의 강가에서\n"));
    }

    /// 가사 첫 줄이 곡 제목과 같아도 한 번뿐이면 (둘째 장부터) 가사로 남긴다
    #[test]
    fn title_line_that_is_lyrics_stays() {
        let s = src("나의 갈 길.pptx", &["처음 장\n둘째 줄", "나의 갈 길\n다 가도록"]);
        assert!(plan(&s, &Opts::default()).lyrics(&Opts::default()).0.contains("나의 갈 길\n다 가도록"));
    }

    #[test]
    fn lines_and_dedupe() {
        let s = src("새 노래.pptx", &["가\n나\n다\n라", "후렴 하나\n후렴 둘", "마\n바", "후렴 하나\n후렴 둘"]);
        let two = Opts { lines: 2, ..Opts::default() };
        assert_eq!(plan(&s, &two).lyrics(&two).0.split("\n\n").count(), 5);
        let dd = Opts { dedupe: true, ..Opts::default() };
        let (l, a) = plan(&s, &dd).lyrics(&dd);
        assert_eq!(a, "1절 후렴 2절 후렴");
        let arranged = crate::slides::arrange(crate::slides::lyrics_chunks(&l), &a);
        assert_eq!(arranged.iter().map(|c| c.text.clone()).collect::<Vec<_>>(), ["가\n나\n다\n라", "후렴 하나\n후렴 둘", "마\n바", "후렴 하나\n후렴 둘"], "부를 순서대로면 원본과 같다");
    }

    #[test]
    fn judge_import_undo() {
        let db = Connection::open_in_memory().unwrap();
        crate::songs::ensure_schema(&db).unwrap();
        let lyrics = "주의 길을 따라서 걸어가리라\n어두운 밤에도 노래하리라";
        crate::songs::save_song(&db, &json!({ "title": "주의 길 따라", "lyrics": lyrics })).unwrap();
        crate::songs::save_song(&db, &json!({ "title": "감사의 제단", "lyrics": "전혀 다른 노래 말입니다" })).unwrap();
        let o = Opts::default();
        let srcs = [src("주의 길 따라.pptx", &[lyrics]), src("감사의 제단.pptx", &["감사로 쌓는 제단\n기쁨의 향기"]), src("빛.pptx", &["빛으로 오신 주\n어둠을 밝히시네"]), src("빛 복사본.pptx", &["빛으로 오신 주\n어둠을 밝히시네"]), src("313장 악보.pptx", &["", ""])];
        let plans: Vec<Plan> = srcs.iter().map(|s| plan(s, &o)).collect();
        let st = judge(Library::load(&db), &srcs.iter().zip(&plans).collect::<Vec<_>>(), &o);
        assert!(matches!(st[0], Status::Same(100, _)) && !st[0].default_take());
        assert!(matches!(st[1], Status::TitleOnly(_)));
        assert_eq!(st[2], Status::New);
        assert!(matches!(st[3], Status::Same(..)), "묶음 안의 같은 곡");
        assert_eq!(st[4], Status::NoText);

        let dir = std::env::temp_dir().join(format!("wp-pptimp-{}", crate::util::short_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let mut set = Settings::load(&dir);
        let take: Vec<&Plan> = plans.iter().zip(&st).filter(|(_, s)| s.default_take()).map(|(p, _)| p).collect();
        assert_eq!(import(&db, &mut set, &take, &o).unwrap(), 2);
        assert_eq!(crate::songs::list_songs(&db, "").len(), 4);
        assert_eq!(undoable(&set), 2);
        // 가져온 뒤에 고친 곡은 지우지 않는다
        let edited = crate::songs::list_songs(&db, "빛").into_iter().next().unwrap();
        db.execute("UPDATE Songs SET updated_at = 'later' WHERE id = ?", [edited["id"].as_str().unwrap()]).unwrap();
        assert_eq!(undo(&db, &mut set).unwrap(), (1, 1));
        assert_eq!(crate::songs::list_songs(&db, "").len(), 3);
        assert_eq!(undoable(&set), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 실제 .pptx 를 폴더(하위 포함)에서 읽는다. 원본은 바뀌지 않는다
    #[test]
    fn reads_real_pptx_without_changing_it() {
        let root = std::env::temp_dir().join(format!("wp-pptread-{}", crate::util::short_id("t")));
        let sub = root.join("하위");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("새 아침의 노래.pptx");
        write_pptx(&file, &["새 아침의 노래\n해가 떠오르네", "새 아침의 노래\n주를 찬양해"]);
        std::fs::write(root.join("~$잠금.pptx"), b"x").unwrap();
        std::fs::write(root.join("깨진.pptx"), b"not a zip").unwrap();
        let before = std::fs::read(&file).unwrap();
        let files = collect(&[root.clone()]);
        assert_eq!(files.len(), 2, "{files:?}");
        let good = read(&file);
        assert_eq!(good.slides.len(), 2, "{}", good.error);
        let o = Opts::default();
        assert_eq!(plan(&good, &o).lyrics(&o).0, "해가 떠오르네\n\n주를 찬양해");
        assert!(!read(&root.join("깨진.pptx")).error.is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn write_pptx(path: &Path, slides: &[&str]) {
        const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
        const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let mut add = |name: &str, body: String| {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        };
        let ids: String = (0..slides.len()).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, i + 1)).collect();
        add("ppt/presentation.xml", format!(r#"<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#));
        let rels: String = (0..slides.len()).map(|i| format!(r#"<Relationship Id="rId{n}" Type="{RT}/slide" Target="slides/slide{n}.xml"/>"#, n = i + 1)).collect();
        add("ppt/_rels/presentation.xml.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#));
        for (i, s) in slides.iter().enumerate() {
            let paras: String = s.lines().map(|l| format!("<a:p><a:r><a:t>{l}</a:t></a:r></a:p>")).collect();
            add(&format!("ppt/slides/slide{}.xml", i + 1), format!(r#"<p:sld {NS}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="2" name="t"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr><p:txBody><a:bodyPr/>{paras}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#));
        }
        z.finish().unwrap();
    }
}
