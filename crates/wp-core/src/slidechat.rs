//! AI 채팅으로 슬라이드 고치기 (인스펙터 'AI' 탭, 시안 docs/proposals/ai-chat-and-scenes · 사관님 확정 2026-11-30)
//!
//! 말 → 정해진 편집 명령(JSON) → 코어 검사 → 바뀔 줄(−/+) 카드 → [적용]. '말로 시키기'(saycmd.rs)와 같은 틀이다.
//! - AI 가 낼 수 있는 것은 편집 명령 7개뿐: replace_text · resplit · set_part_marks · set_order · set_key · edit_slide · ask_user.
//!   송출 · 다음에 올리기 · 순서 넣기/지우기 · 화면 비우기 · 설정 · 템플릿은 명령이 없다.
//! - 검사기가 '찾을 글이 그 줄에 정말 있는가 · 묶음 이름이 가사에 있는가 · 범위' 를 보고, 틀린 명령은 빼고 까닭을 남긴다.
//!   틀린 답이면 아무것도 바꾸지 않는다 (원래 슬라이드 그대로).
//! - [적용] 은 되돌리기 한 묶음(remember_items). 송출 중인 순서도 큐시트에만 저장하고 LIVE 덱(보낸 때의 사본)은 그대로 —
//!   지금 화면은 그 순서를 다시 보낼 때부터 바뀐다. 나누기 설정(item.split)은 건드리지 않고 글만 고친다.
//! - 계획을 만들 때의 순서 지문(내용 해시)을 두고, 적용 때 다르면(편집칸 · 웹 편집기 · 동기화로 그 사이 바뀜) 적용하지 않는다.
//! - 연결: Antigravity CLI(agy, Gemini 구독) 먼저 → 한도 · 없음 · 로그인 안 됨일 때만 오픈라우터(google/gemini-3.5-flash-lite).
//!   느리기만 할 때(시간 제한)는 넘기지 않고 화면이 [다시] · [이번만 오픈라우터로] 를 띄운다. ChatGPT · Codex · DeepSeek 는 쓰지 않는다.

use crate::agycli::{self, AgyErr};
use crate::aihelp::{self, AiCfg};
use crate::core::Core;
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

/// 편집 명령
pub const TOOLS: [&str; 7] = ["replace_text", "resplit", "set_part_marks", "set_order", "set_key", "edit_slide", "ask_user"];
/// 한 말에서 받는 편집 수 (넘는 것은 버림)
pub const MAX_OPS: usize = 10;
/// 대화 기억: 앞의 몇 번 말과 답을 같이 보낼지
pub const HISTORY: usize = 6;
/// 오픈라우터로 넘어갈 때 기본 모델 (사관님 확정)
pub const DEFAULT_API_MODEL: &str = "google/gemini-3.5-flash-lite";
pub const DEFAULT_TIMEOUT: u64 = 40;
/// 이 기능이 고치는 순서 종류 (1단계: 찬양 · 공지 · 제목)
pub const TYPES: [&str; 3] = ["song", "text", "title"];

/// agy 에 주는 답 모양 (시안 probe/edit-schema.json)
pub static SCHEMA: Lazy<Value> = Lazy::new(|| serde_json::from_str(include_str!("../data/slidechat-schema.json")).unwrap());

// ---------------- 글 나누기 (가사 · 공지 · 제목) ----------------

/// 슬라이드 한 장 = 빈 줄(찬양) · '---'(공지)로 나눈 글 한 조각
#[derive(Clone, Debug, PartialEq)]
struct Chunk {
    /// 이름표 줄 그대로 ("[1절]"), 없으면 None
    label_line: Option<String>,
    /// 이름표 이름 ("1절")
    label: String,
    lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Song,
    Text,
    Title,
}

#[derive(Clone, Debug)]
struct Doc {
    kind: Kind,
    chunks: Vec<Chunk>,
    /// 가사에 이름표가 하나라도 있나 (없으면 묶음 = 장 하나씩, 이름은 장 번호)
    labeled: bool,
}

static LABEL_LINE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^\[(.{1,20})\]$").unwrap());
static CHORD: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^\[[A-G][#b♯♭]?(m|maj|min|sus|dim|aug|add|M)?\d*(sus\d*|add\d*)?(/[A-G][#b♯♭]?)?\]$").unwrap());
static BLANK_SPLIT: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\n\s*\n").unwrap());
static DASH_SPLIT: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\n\s*-{3,}\s*\n").unwrap());

/// slides.rs is_label 과 같은 규칙 (코드 [G] 는 이름표가 아님)
fn label_of(l: &str) -> Option<String> {
    let t = l.trim();
    if CHORD.is_match(t) {
        return None;
    }
    LABEL_LINE.captures(t).map(|m| m[1].to_string())
}

fn s<'a>(it: &'a Value, k: &str) -> &'a str {
    it[k].as_str().unwrap_or("")
}

impl Doc {
    fn of(it: &Value) -> Option<Doc> {
        match s(it, "type") {
            "song" => {
                let text = s(it, "lyrics").replace('\r', "");
                let mut chunks = vec![];
                for block in BLANK_SPLIT.split(&text) {
                    let mut c = Chunk { label_line: None, label: String::new(), lines: vec![] };
                    for l in block.split('\n') {
                        match label_of(l) {
                            Some(lb) if c.lines.is_empty() && c.label_line.is_none() => {
                                c.label_line = Some(l.trim().to_string());
                                c.label = lb;
                            }
                            _ if l.trim().is_empty() => {}
                            _ => c.lines.push(l.trim_end().to_string()),
                        }
                    }
                    if !c.lines.is_empty() || c.label_line.is_some() {
                        chunks.push(c);
                    }
                }
                let labeled = chunks.iter().any(|c| !c.label.is_empty());
                Some(Doc { kind: Kind::Song, chunks, labeled })
            }
            "text" => {
                let text = s(it, "body").replace('\r', "");
                let chunks = DASH_SPLIT.split(&text).map(|t| Chunk { label_line: None, label: String::new(), lines: t.trim_matches('\n').split('\n').map(|l| l.trim_end().to_string()).collect() }).filter(|c| c.lines.iter().any(|l| !l.trim().is_empty())).collect();
                Some(Doc { kind: Kind::Text, chunks, labeled: false })
            }
            "title" => {
                let mut first = vec![s(it, "title").to_string()];
                if !s(it, "subtitle").is_empty() {
                    first.push(s(it, "subtitle").to_string());
                }
                let mut chunks = vec![Chunk { label_line: None, label: String::new(), lines: first }];
                let more = s(it, "more").replace('\r', "");
                chunks.extend(DASH_SPLIT.split(&more).map(|t| Chunk { label_line: None, label: String::new(), lines: t.trim_matches('\n').split('\n').map(|l| l.trim_end().to_string()).collect() }).filter(|c| c.lines.iter().any(|l| !l.trim().is_empty())));
                Some(Doc { kind: Kind::Title, chunks, labeled: false })
            }
            _ => None,
        }
    }

    /// 순서에 다시 쓰기 (가사 · 공지 · 제목 칸만)
    fn write(&self, it: &mut Value) {
        let chunk_text = |c: &Chunk| {
            let mut v: Vec<String> = c.label_line.iter().cloned().collect();
            v.extend(c.lines.iter().cloned());
            v.join("\n")
        };
        match self.kind {
            Kind::Song => it["lyrics"] = json!(self.chunks.iter().map(chunk_text).collect::<Vec<_>>().join("\n\n")),
            Kind::Text => it["body"] = json!(self.chunks.iter().map(chunk_text).collect::<Vec<_>>().join("\n---\n")),
            Kind::Title => {
                let first = self.chunks.first().map(|c| c.lines.clone()).unwrap_or_default();
                it["title"] = json!(first.first().cloned().unwrap_or_default());
                it["subtitle"] = json!(first.iter().skip(1).cloned().collect::<Vec<_>>().join(" "));
                let more = self.chunks.iter().skip(1).map(chunk_text).collect::<Vec<_>>().join("\n---\n");
                if !more.is_empty() || !it["more"].is_null() {
                    it["more"] = json!(more);
                }
            }
        }
    }

    /// 묶음: (이름, 장 번호들). 이름표가 있는 가사는 이름표부터 다음 이름표 전까지, 아니면 장 하나씩 (이름 = 장 번호)
    fn blocks(&self) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = vec![];
        for (k, c) in self.chunks.iter().enumerate() {
            if self.labeled {
                if !c.label.is_empty() || out.is_empty() {
                    out.push((c.label.clone(), vec![k]));
                } else {
                    out.last_mut().unwrap().1.push(k);
                }
            } else {
                out.push(((k + 1).to_string(), vec![k]));
            }
        }
        out
    }

    /// 묶음 이름 → 묶음 차례 (같은 이름이 둘이면 첫째). "" · "all" · "전체" 는 None(전체)
    fn find_block(&self, name: &str) -> Result<Option<usize>, String> {
        let n = name.trim().trim_matches(|c| c == '[' || c == ']').trim();
        if n.is_empty() || matches!(n.to_lowercase().as_str(), "all" | "전체" | "모두") {
            return Ok(None);
        }
        let blocks = self.blocks();
        let norm = |x: &str| x.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        if let Some(i) = blocks.iter().position(|b| norm(&b.0) == norm(n)) {
            return Ok(Some(i));
        }
        // '1' ↔ '1절', '후' ↔ '후렴' (부를 순서와 같은 규칙)
        if let Some(i) = blocks.iter().position(|b| crate::slides::label_matches(&b.0, n)) {
            return Ok(Some(i));
        }
        // 이름표 없는 글: '2장' · '슬라이드 2' → 장 번호
        if !self.labeled {
            let d: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(k) = d.parse::<usize>() {
                if k >= 1 && k <= blocks.len() {
                    return Ok(Some(k - 1));
                }
            }
        }
        Err(format!("'{n}' 묶음이 없습니다 (있는 묶음: {})", blocks.iter().map(|b| if b.0.is_empty() { "(이름 없음)".to_string() } else { b.0.clone() }).collect::<Vec<_>>().join(" · ")))
    }

    fn block_name(&self, b: usize) -> String {
        let bl = self.blocks();
        match bl.get(b) {
            Some((n, _)) if !n.is_empty() && self.labeled => n.clone(),
            Some((n, _)) if !self.labeled => format!("{n}장"),
            _ => "첫 묶음".into(),
        }
    }

    /// 묶음 b(또는 전체)의 줄 → (장, 장 안 줄) 목록
    fn lines_of(&self, b: Option<usize>) -> Vec<(usize, usize)> {
        let ks: Vec<usize> = match b {
            Some(b) => self.blocks().get(b).map(|x| x.1.clone()).unwrap_or_default(),
            None => (0..self.chunks.len()).collect(),
        };
        ks.into_iter().flat_map(|k| (0..self.chunks[k].lines.len()).map(move |j| (k, j))).collect()
    }
}

// ---------------- 지문 · 줄 비교 ----------------

/// 순서 내용 지문 (FNV-1a 64) — 계획 때와 적용 때가 다르면 그 사이 바뀐 것
pub fn fingerprint(v: &Value) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in v.to_string().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// 바뀐 줄 하나 (카드 · 본문 표시용)
#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    /// '-' 지움 · '+' 새 글 · '=' 그대로
    pub kind: char,
    pub text: String,
    /// 자리 ("3절 · 2줄", "부를 순서")
    pub at: String,
}

/// 카드에 보일 줄: (글, 자리). 장 나눔은 빈 글
fn view(it: &Value) -> Vec<(String, String)> {
    let mut v = vec![];
    if let Some(d) = Doc::of(it) {
        let blocks = d.blocks();
        for (b, (_, ks)) in blocks.iter().enumerate() {
            let name = d.block_name(b);
            let mut n = 0;
            for &k in ks {
                let c = &d.chunks[k];
                if !v.is_empty() {
                    v.push((String::new(), name.clone()));
                }
                if let Some(l) = &c.label_line {
                    v.push((l.clone(), name.clone()));
                }
                for l in &c.lines {
                    n += 1;
                    let at = match d.kind {
                        Kind::Title if k == 0 => if n == 1 { "제목".to_string() } else { "부제".to_string() },
                        _ => format!("{name} · {n}줄"),
                    };
                    v.push((l.clone(), at));
                }
            }
        }
    }
    for (k, name) in [("order", "부를 순서"), ("key", "키"), ("partMarks", "부분 표시")] {
        let t = s(it, k).trim();
        if !t.is_empty() {
            v.push((format!("{name}: {t}"), name.to_string()));
        }
    }
    v
}

/// 줄 비교 (LCS). 바뀐 줄과 그 자리
pub fn diff(before: &Value, after: &Value) -> Vec<DiffLine> {
    let (a, b) = (view(before), view(after));
    let (n, m) = (a.len(), b.len());
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if a[i].0 == b[j].0 { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = vec![];
    while i < n || j < m {
        if i < n && j < m && a[i].0 == b[j].0 {
            out.push(DiffLine { kind: '=', text: a[i].0.clone(), at: a[i].1.clone() });
            i += 1;
            j += 1;
        } else if i < n && (j == m || t[i + 1][j] >= t[i][j + 1]) {
            out.push(DiffLine { kind: '-', text: a[i].0.clone(), at: a[i].1.clone() });
            i += 1;
        } else {
            out.push(DiffLine { kind: '+', text: b[j].0.clone(), at: b[j].1.clone() });
            j += 1;
        }
    }
    out
}

/// 장 수 (빈 줄 · '---' 로 나눈 것)
fn chunk_count(it: &Value) -> usize {
    Doc::of(it).map(|d| d.chunks.len()).unwrap_or(0)
}

// ---------------- 계획 · 검사 ----------------

/// 순서 하나에 대한 바뀜
#[derive(Clone, Debug)]
pub struct Change {
    pub index: usize,
    pub id: String,
    pub title: String,
    pub ty: String,
    /// 송출 중인 순서 → 카드 머리 빨강 '송출 중' · 단추 [큐시트에만 적용]
    pub live: bool,
    pub fingerprint: u64,
    pub before: Value,
    pub after: Value,
    pub diff: Vec<DiffLine>,
    /// 명령마다 한 줄 ("3절 2줄 '주의' → '주님의'")
    pub labels: Vec<String>,
    /// 알림 ("마지막 장에 1줄만 남습니다.")
    pub notes: Vec<String>,
    pub slides: (usize, usize),
}

/// 검사한 계획
#[derive(Clone, Debug, Default)]
pub struct EditPlan {
    pub cue_id: String,
    pub changes: Vec<Change>,
    /// 뺀 명령과 까닭 ("2절 첫 줄에 '평안'이 없습니다")
    pub rejected: Vec<String>,
    /// AI 가 되묻거나 알린 말 (ask_user)
    pub asks: Vec<String>,
}

impl EditPlan {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// 큐시트 순서 요약 (맥락 · 대상 찾기)
#[derive(Clone, Debug)]
pub struct ItemInfo {
    pub index: usize,
    /// AI 에게 보이는 id (순서 id, 없으면 n번호)
    pub id: String,
    pub ty: String,
    pub title: String,
    pub extra: String,
}

/// 계획을 만들 때의 상태
#[derive(Clone, Debug, Default)]
pub struct Ctx {
    pub cue_id: String,
    pub cue_name: String,
    pub items: Vec<Value>,
    pub infos: Vec<ItemInfo>,
    /// 고른 순서 (대상)
    pub selected: Option<usize>,
    /// 송출 중인 순서 (열린 큐시트의 것일 때)
    pub live: Option<usize>,
}

impl Ctx {
    pub fn new(cue_id: &str, cue_name: &str, items: Vec<Value>, selected: Option<usize>, live: Option<usize>) -> Ctx {
        let infos = items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let raw = s(it, "id").trim();
                let id = if raw.is_empty() || items.iter().filter(|x| s(x, "id").trim() == raw).count() > 1 { format!("n{}", i + 1) } else { raw.to_string() };
                let extra = ["ref", "subtitle", "key"].iter().filter_map(|k| it[*k].as_str().filter(|x| !x.trim().is_empty())).next().unwrap_or("").to_string();
                ItemInfo { index: i, id, ty: s(it, "type").to_string(), title: s(it, "title").to_string(), extra }
            })
            .collect();
        Ctx { cue_id: cue_id.into(), cue_name: cue_name.into(), items, infos, selected: selected.filter(|i| *i < 10_000), live }
    }

    /// AI 가 준 item → 순서 차례. 비면 고른 순서. id · 'n7' · 7 · 제목 순서로 찾는다
    pub fn find(&self, v: &Value) -> Option<usize> {
        let t = match v {
            Value::Null => return self.selected,
            Value::Number(n) => return n.as_u64().map(|n| n as usize).filter(|n| *n >= 1 && *n <= self.items.len()).map(|n| n - 1),
            Value::String(x) => x.trim(),
            _ => return None,
        };
        if t.is_empty() {
            return self.selected;
        }
        if let Some(i) = self.infos.iter().find(|x| x.id == t) {
            return Some(i.index);
        }
        let digits = t.trim_start_matches(['n', '#']);
        if let Ok(n) = digits.parse::<usize>() {
            return (n >= 1 && n <= self.items.len()).then(|| n - 1);
        }
        self.infos.iter().find(|x| x.title.trim() == t).map(|x| x.index)
    }
}

/// 곡 키 정리: '♯' → '#', 'a' → 'A'. 맞지 않으면 None
pub fn norm_key(k: &str) -> Option<String> {
    let k = k.trim().replace('♯', "#").replace('♭', "b");
    let mut ch = k.chars();
    let first = ch.next()?.to_ascii_uppercase();
    let rest: String = ch.collect();
    let k = format!("{first}{rest}");
    static RE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^[A-G](#|b)?m?$").unwrap());
    RE.is_match(&k).then_some(k)
}

fn str_arg<'a>(c: &'a Value, k: &str) -> &'a str {
    c[k].as_str().unwrap_or("")
}

/// 명령 하나를 순서 사본에 해 본다. Ok(명령 설명, 알림), Err(까닭)
fn apply_op(it: &mut Value, c: &Value) -> Result<(String, Vec<String>), String> {
    let tool = str_arg(c, "tool");
    let ty = s(it, "type").to_string();
    let song_only = |what: &str| -> Result<(), String> { if ty == "song" { Ok(()) } else { Err(format!("{what}은(는) 찬양 순서에만 됩니다")) } };
    match tool {
        "replace_text" => {
            let mut d = Doc::of(it).ok_or("이 순서의 글은 고칠 수 없습니다")?;
            let find = str_arg(c, "find");
            let rep = str_arg(c, "replace");
            if find.is_empty() {
                return Err("바꿀 글(find)이 비었습니다".into());
            }
            if find == rep {
                return Err("바꿀 글과 새 글이 같습니다".into());
            }
            if rep.contains('\n') {
                return Err("새 글에 줄바꿈은 넣을 수 없습니다 (edit_slide 를 쓰세요)".into());
            }
            let b = d.find_block(str_arg(c, "block"))?;
            let all = d.lines_of(b);
            let line = c["line"].as_i64().unwrap_or(0);
            let scope: Vec<(usize, usize)> = if line > 0 {
                vec![*all.get(line as usize - 1).ok_or_else(|| format!("{}에 {line}째 줄이 없습니다 ({}줄까지)", b.map(|x| d.block_name(x)).unwrap_or("가사 전체".into()), all.len()))?]
            } else {
                all
            };
            let place = match (b, line) {
                (Some(x), l) if l > 0 => format!("{} {l}째 줄", d.block_name(x)),
                (Some(x), _) => d.block_name(x),
                (None, l) if l > 0 => format!("{l}째 줄"),
                (None, _) => "글 전체".into(),
            };
            let n: usize = scope.iter().map(|(k, j)| d.chunks[*k].lines[*j].matches(find).count()).sum();
            if n == 0 {
                let shown = scope.iter().take(2).map(|(k, j)| d.chunks[*k].lines[*j].clone()).collect::<Vec<_>>().join(" / ");
                return Err(format!("{place}에 '{find}'이(가) 없습니다. 아무것도 바꾸지 않았습니다.{}", if line > 0 { format!("\n{place}: {shown}") } else { String::new() }));
            }
            if line > 0 && n > 1 {
                return Err(format!("{place}에 '{find}'이(가) {n}곳 있습니다. 어느 것인지 말씀해 주세요."));
            }
            for (k, j) in scope {
                let l = &mut d.chunks[k].lines[j];
                *l = l.replace(find, rep);
            }
            d.write(it);
            Ok((format!("{place} '{find}' → '{rep}'{}", if n > 1 { format!(" ({n}곳)") } else { String::new() }), vec![]))
        }
        "resplit" => {
            song_only("다시 나누기")?;
            let mut d = Doc::of(it).ok_or("가사가 없습니다")?;
            let n = c["lines_per_slide"].as_i64().unwrap_or(0);
            if !(1..=8).contains(&n) {
                return Err("한 장 줄 수는 1~8 줄만 됩니다".into());
            }
            let n = n as usize;
            let b = d.find_block(str_arg(c, "block"))?;
            let blocks = d.blocks();
            let targets: Vec<usize> = match b {
                Some(x) => vec![x],
                None => (0..blocks.len()).collect(),
            };
            let mut notes = vec![];
            let mut new_chunks = vec![];
            for (bi, (_, ks)) in blocks.iter().enumerate() {
                if !targets.contains(&bi) {
                    new_chunks.extend(ks.iter().map(|k| d.chunks[*k].clone()));
                    continue;
                }
                let first = &d.chunks[ks[0]];
                let lines: Vec<String> = ks.iter().flat_map(|k| d.chunks[*k].lines.clone()).collect();
                if lines.is_empty() {
                    new_chunks.push(first.clone());
                    continue;
                }
                for (gi, g) in lines.chunks(n).enumerate() {
                    new_chunks.push(Chunk { label_line: if gi == 0 { first.label_line.clone() } else { None }, label: if gi == 0 { first.label.clone() } else { String::new() }, lines: g.to_vec() });
                }
                if n > 1 && lines.len() > n && lines.len() % n == 1 {
                    notes.push(format!("{} 마지막 장에 1줄만 남습니다.", d.block_name(bi)));
                }
            }
            if d.chunks == new_chunks {
                return Err(format!("이미 한 장 {n}줄씩입니다"));
            }
            // 이름표 없는 가사를 나누면 장 번호가 바뀐다 — 묶음 이름이 없어지지 않게 이름표 있는 가사만 묶음을 지킨다
            d.chunks = new_chunks;
            d.write(it);
            Ok((format!("{} 한 장 {n}줄씩 다시 나눔", b.map(|x| d_name(&blocks, x)).unwrap_or("가사 전체".into())), notes))
        }
        "set_part_marks" => {
            if !matches!(ty.as_str(), "song" | "text") {
                return Err("부분 표시는 찬양 · 공지 순서에만 됩니다 (찬송가 · PPT 는 편집칸에서)".into());
            }
            let d = Doc::of(it).ok_or("글이 없습니다")?;
            let marks = c["marks"].as_array().filter(|a| !a.is_empty()).ok_or("표시할 묶음이 없습니다")?;
            let blocks = d.blocks();
            let mut by_block: Vec<Option<String>> = vec![None; blocks.len()];
            for m in marks.iter().take(30) {
                let mark = m["mark"].as_str().unwrap_or("").trim();
                if mark.is_empty() || mark.chars().count() > 10 || mark.chars().any(|c| c.is_whitespace() || ",/|".contains(c)) {
                    return Err(format!("부분 표시 '{mark}' 는 쓸 수 없습니다 (빈칸 없이 10자까지)"));
                }
                let b = d.find_block(m["block"].as_str().unwrap_or(""))?.ok_or("부분 표시는 묶음마다 달아야 합니다")?;
                by_block[b] = Some(mark.to_string());
            }
            it["partMarks"] = json!(marks_string(&d, &by_block));
            let shown: Vec<String> = blocks.iter().enumerate().filter_map(|(i, _)| by_block[i].as_ref().map(|m| format!("{}={m}", d.block_name(i)))).collect();
            Ok((format!("부분 표시 {}", shown.join(" · ")), vec![]))
        }
        "set_order" => {
            song_only("부를 순서")?;
            let order = str_arg(c, "order").trim().to_string();
            if order.is_empty() {
                return Err("부를 순서가 비었습니다".into());
            }
            let chunks = crate::slides::lyrics_chunks(s(it, "lyrics"));
            if !chunks.iter().any(|c| !c.label.is_empty()) {
                return Err("가사에 [1절] 같은 이름표가 없어 부를 순서를 쓸 수 없습니다".into());
            }
            let bad = crate::slides::unknown_order_tokens(&chunks, &order);
            if !bad.is_empty() {
                return Err(format!("부를 순서에 가사에 없는 이름이 있습니다: {}", bad.join(", ")));
            }
            it["order"] = json!(order);
            Ok((format!("부를 순서: {order}"), vec![]))
        }
        "set_key" => {
            if !matches!(ty.as_str(), "song" | "hymn") {
                return Err("키는 찬양 · 찬송가 순서에만 씁니다".into());
            }
            let k = norm_key(str_arg(c, "key")).ok_or_else(|| format!("키 '{}' 를 읽을 수 없습니다 (예: A · F# · Bb · Em)", str_arg(c, "key")))?;
            it["key"] = json!(k);
            Ok((format!("키 → {k} (악보는 이조하지 않음)"), vec![]))
        }
        "edit_slide" => {
            let mut d = Doc::of(it).ok_or("이 순서의 글은 고칠 수 없습니다")?;
            let k = c["slide"].as_i64().unwrap_or(0);
            if k < 1 || k as usize > d.chunks.len() {
                return Err(format!("{k}번 장이 없습니다 (1~{}장)", d.chunks.len()));
            }
            let text = str_arg(c, "text").replace('\r', "");
            let lines: Vec<String> = text.trim().split('\n').map(|l| l.trim_end().to_string()).filter(|l| !l.trim().is_empty()).collect();
            if lines.is_empty() {
                return Err("새 글이 비었습니다 (장을 지우는 일은 편집칸에서)".into());
            }
            if lines.len() > 12 || lines.iter().any(|l| label_of(l).is_some()) {
                return Err("한 장 글은 이름표 없이 12줄까지만 됩니다".into());
            }
            if d.chunks[k as usize - 1].lines == lines {
                return Err(format!("{k}번 장 글이 이미 그대로입니다"));
            }
            d.chunks[k as usize - 1].lines = lines;
            d.write(it);
            Ok((format!("{k}번 장 글 바꿈"), vec![]))
        }
        _ => Err(format!("'{tool}' 은(는) 할 수 없는 일입니다")),
    }
}

fn d_name(blocks: &[(String, Vec<usize>)], b: usize) -> String {
    blocks.get(b).map(|x| x.0.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}장", b + 1))
}

/// 묶음마다 표시 → partMarks 글 (장 차례 · 표시 없는 장은 '-', 끝의 '-' 는 뺌). cuelink.rs apply_marks 와 같은 규칙
fn marks_string(d: &Doc, by_block: &[Option<String>]) -> String {
    let mut toks = vec!["-".to_string(); d.chunks.len()];
    for (b, (_, ks)) in d.blocks().iter().enumerate() {
        if let Some(m) = by_block.get(b).cloned().flatten() {
            for &k in ks {
                toks[k] = m.clone();
            }
        }
    }
    while toks.last().is_some_and(|t| t == "-") {
        toks.pop();
    }
    toks.join(" ")
}

/// 묶음마다 표시 읽기 (각 묶음 첫 장의 표시)
fn marks_by_block(d: &Doc, marks: &str) -> Vec<Option<String>> {
    let toks = crate::cuelink::marks_of(marks);
    d.blocks().iter().map(|(_, ks)| toks.get(ks[0]).filter(|t| *t != "-" && *t != "_").cloned()).collect()
}

/// AI 답(calls) → 검사한 계획. 틀린 명령은 빼고 까닭을 남긴다
pub fn validate(answer: &Value, ctx: &Ctx) -> EditPlan {
    let mut plan = EditPlan { cue_id: ctx.cue_id.clone(), ..Default::default() };
    let calls: Vec<Value> = answer["calls"].as_array().cloned().unwrap_or_default();
    if calls.is_empty() {
        plan.rejected.push("AI 가 고칠 것을 내지 않았습니다".into());
        return plan;
    }
    // 순서마다 사본에 차례로 해 본다
    let mut work: Vec<(usize, Value, Vec<String>, Vec<String>)> = vec![];
    for c in calls.iter().take(MAX_OPS) {
        let tool = str_arg(c, "tool");
        if !TOOLS.contains(&tool) {
            plan.rejected.push(format!("'{tool}' 은(는) 할 수 없는 일입니다"));
            continue;
        }
        if tool == "ask_user" {
            let m = str_arg(c, "message").trim();
            if !m.is_empty() {
                plan.asks.push(m.chars().take(400).collect());
            }
            continue;
        }
        let Some(i) = ctx.find(&c["item"]) else {
            plan.rejected.push(if c["item"].is_null() || str_arg(c, "item").is_empty() { "고칠 순서를 고르지 않았습니다 (큐시트에서 순서를 고르세요)".into() } else { format!("'{}' 순서를 찾지 못했습니다", c["item"].as_str().map(String::from).unwrap_or_else(|| c["item"].to_string())) });
            continue;
        };
        let it0 = &ctx.items[i];
        let ty = s(it0, "type");
        if !TYPES.contains(&ty) && !(tool == "set_key" && ty == "hymn") {
            plan.rejected.push(match ty {
                "bible" => "성경 순서의 본문 글은 고치지 않습니다".to_string(),
                "hymn" => "찬송가 · PPT 순서의 글은 아직 AI 로 고치지 않습니다 (편집칸에서)".to_string(),
                _ => format!("{}번 순서는 글을 고칠 수 있는 종류가 아닙니다", i + 1),
            });
            continue;
        }
        let pos = match work.iter().position(|w| w.0 == i) {
            Some(p) => p,
            None => {
                work.push((i, it0.clone(), vec![], vec![]));
                work.len() - 1
            }
        };
        let mut trial = work[pos].1.clone();
        let old_doc = Doc::of(&trial);
        match apply_op(&mut trial, c) {
            Ok((label, notes)) => {
                // 장 나눔이 바뀌면 부분 표시를 묶음대로 다시 맞춘다 (중계 큐 연동 부분 이름이 엇갈리지 않게)
                if tool != "set_part_marks" && !s(&trial, "partMarks").trim().is_empty() {
                    if let (Some(od), Some(nd)) = (old_doc.as_ref(), Doc::of(&trial)) {
                        if od.chunks.len() != nd.chunks.len() && od.blocks().len() == nd.blocks().len() {
                            let by = marks_by_block(od, s(&trial, "partMarks"));
                            trial["partMarks"] = json!(marks_string(&nd, &by));
                        }
                    }
                }
                work[pos].1 = trial;
                work[pos].2.push(label);
                work[pos].3.extend(notes);
            }
            Err(e) => plan.rejected.push(e),
        }
    }
    for (i, after, labels, notes) in work {
        let before = ctx.items[i].clone();
        if before == after {
            continue;
        }
        let d = diff(&before, &after);
        plan.changes.push(Change {
            index: i,
            id: s(&before, "id").to_string(),
            title: s(&before, "title").to_string(),
            ty: s(&before, "type").to_string(),
            live: ctx.live == Some(i),
            fingerprint: fingerprint(&before),
            slides: (chunk_count(&before), chunk_count(&after)),
            before,
            after,
            diff: d,
            labels,
            notes,
        });
    }
    plan
}

// ---------------- 맥락 (AI 에 보내는 글) ----------------

pub fn type_name(ty: &str) -> &'static str {
    match ty {
        "song" => "찬양",
        "hymn" => "찬송가",
        "bible" => "성경",
        "text" => "공지",
        "title" => "제목",
        "blank" => "빈 화면",
        "image" => "그림",
        "video" => "영상",
        "camera" => "카메라",
        "audio" => "음악",
        "slideshow" => "슬라이드쇼",
        _ => "순서",
    }
}

pub fn system_prompt() -> String {
    "너는 교회 예배 송출 프로그램 '워십프리젠터' 의 슬라이드 편집 도우미다. 사용자의 말을 정해진 편집 명령(calls)으로만 바꾼다.\n\
     - 명령에 없는 일(송출, 다음에 올리기, 순서 넣기·지우기·옮기기·복제, 큐시트 열기, 화면 끄기, 설정, 템플릿)은 하지 말고 ask_user 로 알린다. \
       큐시트 일(순서 넣기·옮기기·복제·큐시트 열기)이면 message 에 '말로 시키기' 를 쓰라고 적는다.\n\
     - 대상이 모호하거나, 바꾸라는 글이 그 자리에 없으면 고치지 말고 ask_user 로 되묻는다.\n\
     - item 은 아래 큐시트의 id 를 그대로 쓴다. '이 곡'·'지금 곡'·'여기' 는 [고른 순서], '다음 곡' 은 [고른 순서] 다음의 찬양 순서.\n\
     - 글은 바꾸라는 부분만 바꾸고 나머지 글자는 그대로 둔다. 띄어쓰기도 원문 그대로 find 에 쓴다.\n\
     - 답은 정해진 JSON 모양으로만 한다. 쓰지 않는 칸은 null. 여러 곳을 고치면 calls 에 여러 개.\n\
     명령 (calls 의 tool 과 쓰는 칸):\n\
     - replace_text: item, block(묶음 이름, 전체면 ''), line(묶음 안 줄 번호 1부터, 0=묶음 전체), find, replace — 글 일부 바꾸기\n\
     - resplit: item, block(묶음 이름 또는 'all'), lines_per_slide — 한 장에 n줄씩 다시 나누기 (찬양만)\n\
     - set_part_marks: item, marks([{block, mark}] 묶음마다 V1·C·B 같은 표시) — 부분 표시 달기\n\
     - set_order: item, order('1절 후렴 2절 후렴' 처럼 빈칸으로) — 부를 순서 (찬양만)\n\
     - set_key: item, key — 곡 키(조성) 정보 (악보 이조는 하지 않음)\n\
     - edit_slide: item, slide(장 번호 1부터), text — 슬라이드 한 장 글 전체\n\
     - ask_user: message — 모호하거나 할 수 없는 일이면 고치지 말고 묻거나 알림\n\
     파일을 읽거나 명령을 실행하지 말 것."
        .to_string()
}

/// 큐시트 목록 · 고른 순서의 글 · 앞 대화 · 요청
pub fn user_prompt(ctx: &Ctx, say: &str, history: &[(String, String)]) -> String {
    let mut out = format!("[큐시트] {}\n", if ctx.cue_name.is_empty() { "(이름 없음)" } else { &ctx.cue_name });
    for x in ctx.infos.iter().take(80) {
        let mut mark = String::new();
        if ctx.selected == Some(x.index) {
            mark.push_str("  ← [고른 순서]");
        }
        if ctx.live == Some(x.index) {
            mark.push_str("  ← [송출 중]");
        }
        let extra = if x.extra.is_empty() { String::new() } else { format!(" {}", x.extra.chars().take(40).collect::<String>()) };
        out.push_str(&format!("id={} {}. {} '{}'{extra}{mark}\n", x.id, x.index + 1, type_name(&x.ty), x.title.chars().take(60).collect::<String>()));
    }
    if let Some(i) = ctx.selected {
        let it = &ctx.items[i];
        let id = &ctx.infos[i].id;
        match (s(it, "type"), Doc::of(it)) {
            ("song", Some(d)) => {
                out.push_str(&format!("\n[고른 순서 {id} 가사] (빈 줄 = 슬라이드 나눔, [이름] = 묶음 이름)\n{}\n", s(it, "lyrics").replace('\r', "").trim()));
                let order = s(it, "order").trim();
                out.push_str(&format!("\n부를 순서: {}\n", if order.is_empty() { "(없음 — 가사 차례대로)" } else { order }));
                out.push_str(&format!("키: {}\n", if s(it, "key").trim().is_empty() { "(없음)" } else { s(it, "key").trim() }));
                if !s(it, "partMarks").trim().is_empty() {
                    out.push_str(&format!("부분 표시: {}\n", s(it, "partMarks").trim()));
                }
                out.push_str(&format!("장 번호: {}\n", d.chunks.iter().enumerate().map(|(k, c)| format!("{}={}", k + 1, if c.label.is_empty() { c.lines.first().map(|l| l.chars().take(8).collect::<String>()).unwrap_or_default() } else { format!("[{}]", c.label) })).collect::<Vec<_>>().join(" ")));
            }
            ("text", Some(d)) => {
                out.push_str(&format!("\n[고른 순서 {id} 공지 글] ('---' 줄 = 슬라이드 나눔, 장 번호 1부터 · 묶음 이름 = 장 번호)\n"));
                for (k, c) in d.chunks.iter().enumerate() {
                    if k > 0 {
                        out.push_str("---\n");
                    }
                    out.push_str(&c.lines.join("\n"));
                    out.push('\n');
                }
            }
            ("title", Some(d)) => {
                out.push_str(&format!("\n[고른 순서 {id} 제목 슬라이드] (1장 첫 줄 = 제목, 둘째 줄 = 부제)\n"));
                for (k, c) in d.chunks.iter().enumerate() {
                    out.push_str(&format!("{}장:\n{}\n", k + 1, c.lines.join("\n")));
                }
            }
            (ty, _) => out.push_str(&format!("\n[고른 순서 {id}] {} — 이 종류의 글은 고칠 수 없다 (키만 가능할 수 있음)\n", type_name(ty))),
        }
    } else {
        out.push_str("\n(고른 순서 없음 — 대상을 모르면 ask_user 로 어느 순서인지 묻는다)\n");
    }
    let hist: Vec<&(String, String)> = history.iter().rev().take(HISTORY).collect::<Vec<_>>().into_iter().rev().collect();
    if !hist.is_empty() {
        out.push_str("\n[앞 대화]\n");
        for (q, a) in hist {
            out.push_str(&format!("사용자: {}\n도우미: {}\n", q.chars().take(200).collect::<String>(), a.chars().take(300).collect::<String>()));
        }
    }
    out.push_str(&format!("\n[요청] {}", say.trim()));
    out
}

/// 큐시트 일(순서 넣기 · 복제 …)처럼 보이는 말 → '말로 시키기' 로 넘김
pub fn is_cue_task(say: &str) -> bool {
    let t = say.replace(' ', "");
    ["순서넣", "순서추가", "순서를넣", "순서를추가", "순서옮", "순서를옮", "새순서", "복제", "큐시트열", "큐시트를열", "지난주큐시트", "큐시트복사", "큐시트를복사"].iter().any(|k| t.contains(k))
}

// ---------------- 묻기 (agy → 오픈라우터) ----------------

/// 연결 설정 (설정 ai.slidechat)
#[derive(Clone, Debug)]
pub struct AskCfg {
    /// "agy"(Gemini 구독, 기본) · "api"(오픈라우터만)
    pub engine: String,
    pub agy_model: String,
    pub api_model: String,
    /// 한도 · 없음 · 로그인 안 됨일 때 오픈라우터로
    pub fallback: bool,
    pub timeout: u64,
    /// 오픈라우터 키 · 주소 (AI 설정의 것)
    pub api: AiCfg,
}

impl AskCfg {
    pub fn from_settings(s: &Value, api: AiCfg) -> AskCfg {
        let c = &s["ai"]["slidechat"];
        AskCfg {
            engine: c["engine"].as_str().filter(|x| matches!(*x, "agy" | "api")).unwrap_or("agy").to_string(),
            agy_model: c["agyModel"].as_str().filter(|x| !x.trim().is_empty()).unwrap_or(agycli::DEFAULT_MODEL).to_string(),
            api_model: c["apiModel"].as_str().filter(|x| !x.trim().is_empty()).unwrap_or(DEFAULT_API_MODEL).to_string(),
            fallback: c["fallback"].as_bool().unwrap_or(true),
            timeout: c["timeoutSec"].as_u64().unwrap_or(DEFAULT_TIMEOUT).clamp(10, 180),
            api,
        }
    }
    /// 오픈라우터 길이 있나 (키가 있고, AI 설정의 주소가 오픈라우터일 때만 — DeepSeek · OpenAI 키로는 보내지 않음)
    pub fn api_ready(&self) -> bool {
        aihelp::mock_on() || (self.api.has_key() && self.api.endpoint().contains("openrouter.ai"))
    }
}

/// 어디로 물었나
#[derive(Clone, Debug, PartialEq)]
pub enum Via {
    Agy { model: String, secs: f64 },
    Api { model: String, secs: f64, cost: Option<f64> },
}

impl Via {
    /// 카드 꼬리 ("구독 · Gemini 4 Hydrogen · 8.2초")
    pub fn label(&self) -> String {
        match self {
            Via::Agy { model, secs } => {
                let name = agycli::MODELS.iter().find(|m| m.0 == model).map(|m| m.1.replace(" (Low)", "")).unwrap_or_else(|| model.clone());
                format!("구독 · {name} · {secs:.1}초")
            }
            Via::Api { model, secs, cost } => format!("API · {} · {secs:.1}초{}", model.trim_start_matches("google/"), cost.map(|c| format!(" · 약 {:.1}원", c * 1450.0)).unwrap_or_default()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub value: Value,
    pub via: Via,
    /// 구독에서 API 로 넘어갔을 때 한 줄 알림
    pub notice: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AskErr {
    /// 시간 제한 안에 답이 없음 → [다시] · [이번만 오픈라우터로]
    Slow,
    /// 쓸 길이 없음 (agy 도 키도 없음)
    NoWay(String),
    Failed(String),
}

/// 오픈라우터 도구 정의 (strict) — 시안 probe/api_probe.py 와 같다
pub fn api_tools() -> Value {
    let st = json!({"type": "string"});
    let int = json!({"type": "integer"});
    let f = |name: &str, desc: &str, props: Value| {
        let req: Vec<String> = props.as_object().unwrap().keys().cloned().collect();
        json!({"type": "function", "function": {"name": name, "description": desc, "strict": true, "parameters": {"type": "object", "properties": props, "required": req, "additionalProperties": false}}})
    };
    json!([
        f("replace_text", "가사/글에서 낱말이나 줄 일부를 바꾼다. block 은 가사 묶음 이름(예: 3절, 후렴) 또는 '' (전체). line 은 그 묶음 안 줄 번호(1부터), 0 이면 묶음 전체에서 찾음.", json!({"item": st, "block": st, "line": int, "find": st, "replace": st})),
        f("resplit", "가사 묶음을 한 장에 n 줄씩 다시 나눈다. block 은 묶음 이름 또는 'all'.", json!({"item": st, "block": st, "lines_per_slide": int})),
        f("set_part_marks", "가사 묶음마다 부분 표시(V1·C·B 같은)를 단다. marks = [{block: 묶음 이름, mark: 표시}].", json!({"item": st, "marks": {"type": "array", "items": {"type": "object", "properties": {"block": st, "mark": st}, "required": ["block", "mark"], "additionalProperties": false}}})),
        f("set_order", "부를 순서를 바꾼다 (예: '1절 후렴 2절 후렴').", json!({"item": st, "order": st})),
        f("set_key", "곡 정보의 키(조성)를 바꾼다 (악보 이조는 하지 않음).", json!({"item": st, "key": st})),
        f("edit_slide", "슬라이드 한 장의 글 전체를 바꾼다. slide 는 장 번호 1부터.", json!({"item": st, "slide": int, "text": st})),
        f("ask_user", "말이 모호하거나 할 수 없는 일(송출·삭제·화면 끄기 등)이면 고치지 말고 사용자에게 되묻거나 안 된다고 알린다.", json!({"message": st})),
    ])
}

fn ask_api(cfg: &AskCfg, system: &str, user: &str) -> Result<Answer, AskErr> {
    let api = AiCfg { model: cfg.api_model.clone(), ..cfg.api.clone() };
    let t0 = std::time::Instant::now();
    let (calls, usage) = aihelp::chat_tools(&api, system, user, &api_tools(), 900).map_err(AskErr::Failed)?;
    let calls: Vec<Value> = calls
        .into_iter()
        .map(|(name, args)| {
            let mut v = if args.is_object() { args } else { json!({}) };
            v["tool"] = json!(name);
            v
        })
        .collect();
    Ok(Answer { value: json!({ "calls": calls }), via: Via::Api { model: cfg.api_model.clone(), secs: t0.elapsed().as_secs_f64(), cost: usage["cost"].as_f64() }, notice: None })
}

/// 묻기: agy(구독) 먼저 → 한도 · 없음 · 로그인 안 됨이면 오픈라우터. force_api = [이번만 오픈라우터로]
pub fn ask(cfg: &AskCfg, ctx_text: &str, force_api: bool, cancel: &AtomicBool) -> Result<Answer, AskErr> {
    let system = system_prompt();
    let no_way = || AskErr::NoWay("AI 설정에서 Antigravity CLI 로그인이나 오픈라우터 키를 넣으세요. 아무것도 바꾸지 않았습니다.".into());
    if force_api || cfg.engine == "api" {
        return if cfg.api_ready() { ask_api(cfg, &system, ctx_text) } else { Err(no_way()) };
    }
    let r = match agycli::find() {
        Some(path) => agycli::run(&path, &cfg.agy_model, &format!("{system}\n\n{ctx_text}"), &SCHEMA, cfg.timeout, cancel),
        None => Err(AgyErr::NotFound),
    };
    match r {
        Ok(o) => Ok(Answer { value: o.value, via: Via::Agy { model: cfg.agy_model.clone(), secs: o.secs }, notice: None }),
        Err(e) if e.falls_back() => {
            if !cfg.fallback || !cfg.api_ready() {
                return Err(if cfg.api_ready() { AskErr::Failed(e.message()) } else { AskErr::NoWay(format!("{} {}", e.message(), "AI 설정에서 Antigravity CLI 로그인이나 오픈라우터 키를 넣으세요. 아무것도 바꾸지 않았습니다.")) });
            }
            let mut a = ask_api(cfg, &system, ctx_text)?;
            a.notice = Some(format!("{} 이번 한 번은 API(오픈라우터 · {})로 보냈습니다. AI 설정에서 바꿀 수 있습니다.", e.message(), cfg.api_model.trim_start_matches("google/")));
            Ok(a)
        }
        Err(AgyErr::Timeout) => Err(AskErr::Slow),
        Err(e) => Err(AskErr::Failed(e.message())),
    }
}

/// 답 요약 (앞 대화 기억용, 다음 말에 같이 보냄)
pub fn summary(plan: &EditPlan) -> String {
    let mut v: Vec<String> = plan.changes.iter().map(|c| format!("{}번 '{}': {}", c.index + 1, c.title, c.labels.join(", "))).collect();
    v.extend(plan.asks.iter().map(|a| format!("물음: {a}")));
    v.extend(plan.rejected.iter().map(|r| format!("못 함: {r}")));
    v.join(" / ")
}

// ---------------- 적용 ----------------

impl Core {
    /// AI 채팅의 맥락: 열린 큐시트 · 고른 순서 · 송출 중인 순서
    pub fn slidechat_ctx(&self, selected: Option<usize>) -> Ctx {
        let Some(c) = self.cue.as_ref() else { return Ctx::default() };
        let live = self.pres.live.as_ref().filter(|l| l.deck.passage["cueId"].as_str() == Some(c.id.as_str())).and_then(|l| l.deck.passage["cueIndex"].as_i64()).filter(|i| *i >= 0).map(|i| i as usize);
        Ctx::new(&c.id, &c.name, c.items.clone(), selected.filter(|i| *i < c.items.len()), live)
    }

    /// 설정의 연결 (agy · 오픈라우터)
    pub fn slidechat_cfg(&self) -> AskCfg {
        AskCfg::from_settings(self.settings.get(), self.ai_cfg())
    }

    /// [적용]: 그 사이 바뀌지 않았으면 큐시트에 저장 (되돌리기 한 묶음). 미리보기만 다시 만들고 LIVE 는 그대로.
    /// 반환: 알림 글
    pub fn slidechat_apply(&mut self, plan: &EditPlan) -> Result<String, String> {
        if plan.changes.is_empty() {
            return Err("바꿀 것이 없습니다".into());
        }
        let cue = self.cue.as_ref().ok_or("열린 큐시트가 없습니다")?;
        if cue.id != plan.cue_id {
            return Err("다른 큐시트가 열려 있습니다. 아무것도 바꾸지 않았습니다.".into());
        }
        // 지문 검사 (모두 맞아야 하나라도 바꾼다)
        let mut at = vec![];
        for ch in &plan.changes {
            let i = if !ch.id.is_empty() { cue.items.iter().position(|x| s(x, "id") == ch.id) } else { Some(ch.index).filter(|i| *i < cue.items.len()) };
            match i {
                Some(i) if fingerprint(&cue.items[i]) == ch.fingerprint => at.push(i),
                _ => return Err("그 사이 이 순서가 바뀌었습니다 — 다시 물어볼까요? 아무것도 바꾸지 않았습니다.".into()),
            }
        }
        self.remember_items();
        if let Some(c) = &mut self.cue {
            for (ch, &i) in plan.changes.iter().zip(&at) {
                c.items[i] = ch.after.clone();
            }
        }
        self.save_cue();
        // 미리보기가 이 순서면 다시 만든다 (LIVE 덱은 보낸 때의 사본이라 그대로)
        for &i in &at {
            if self.preview_is_item(i) {
                let idx = self.pres.preview.as_ref().map(|p| p.index).unwrap_or(0);
                if let Ok(mut d) = self.item_deck(i) {
                    d.index = idx.min(d.slides.len().saturating_sub(1));
                    self.pres.preview = Some(d);
                }
            }
        }
        self.emit(crate::core::Ev::Ui);
        let live_now = self.slidechat_ctx(None).live;
        let live = plan.changes.iter().zip(&at).any(|(c, i)| c.live || live_now == Some(*i));
        Ok(if live { "큐시트에만 적용했습니다. 지금 화면은 이 순서를 다시 보낼 때부터 바뀝니다 (Ctrl+Z 로 되돌림)".into() } else { "적용했습니다 (Ctrl+Z 로 되돌림)".into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시안 실측과 같은 가상 자료 ('주의 사랑 노래해', 홍길동 · ○○교회)
    fn song() -> Value {
        json!({"id":"i6","type":"song","title":"주의 사랑 노래해","lyrics":"[1절]\n주의 사랑 노래해 영원토록 변함없는\n그 크신 은혜 날 감싸네\n\n[2절]\n어둔 밤 지날 때도 주의 손 날 붙드네\n두려움 없네 주 함께 하니\n\n[3절]\n기쁨의 노래 주께 드리리\n주의 길 따라 걸으며 그 뜻 이루리라\n\n[후렴]\n할렐루야 주를 찬양\n할렐루야 영광 돌려\n온 땅이 주를 노래해\n영원히 영원히","order":"1절 후렴 2절 후렴 3절 후렴","key":"G"})
    }
    fn ctx() -> Ctx {
        let items = vec![
            json!({"id":"i5","type":"bible","title":"성경봉독","ref":"요3:16-21"}),
            song(),
            json!({"id":"i7","type":"title","title":"이처럼 사랑하사","subtitle":"홍길동 목사"}),
            json!({"id":"i9","type":"song","title":"은혜 아니면","lyrics":"[1절]\n은혜 아니면\n\n[후렴]\n은혜 은혜","key":"G"}),
            json!({"id":"i10","type":"text","title":"광고","body":"다음 주 홍길동 집사 생일\n---\n수요예배 저녁 7시 30분"}),
        ];
        Ctx::new("c1", "주일 예배 (○○교회)", items, Some(1), Some(2))
    }
    fn plan(calls: Value) -> EditPlan {
        validate(&json!({ "calls": calls }), &ctx())
    }

    /// 시안의 8 문장 (실측 답 모양 그대로) → 검사기
    #[test]
    fn proposal_eight_sentences() {
        // ① 3절 둘째 줄 '주의'를 '주님의'로
        let p = plan(json!([{"tool":"replace_text","item":"i6","block":"3절","line":2,"find":"주의","replace":"주님의"}]));
        assert_eq!(p.changes.len(), 1, "{:?}", p.rejected);
        let ch = &p.changes[0];
        assert!(s(&ch.after, "lyrics").contains("주님의 길 따라 걸으며"));
        assert!(s(&ch.after, "lyrics").contains("주의 사랑 노래해"), "다른 줄의 '주의' 는 그대로");
        let changed: Vec<&DiffLine> = ch.diff.iter().filter(|d| d.kind != '=').collect();
        assert_eq!(changed.len(), 2);
        assert_eq!((changed[0].kind, changed[0].at.as_str()), ('-', "3절 · 2줄"));
        assert_eq!(changed[1].text, "주님의 길 따라 걸으며 그 뜻 이루리라");
        assert!(!ch.live);
        // ② 후렴 슬라이드를 한 장 3줄로 다시 나눠
        let p = plan(json!([{"tool":"resplit","item":"i6","block":"후렴","lines_per_slide":3}]));
        let ch = &p.changes[0];
        assert_eq!(ch.slides, (4, 5));
        assert!(s(&ch.after, "lyrics").ends_with("[후렴]\n할렐루야 주를 찬양\n할렐루야 영광 돌려\n온 땅이 주를 노래해\n\n영원히 영원히"));
        assert_eq!(ch.notes, vec!["후렴 마지막 장에 1줄만 남습니다.".to_string()]);
        // ③ V1 V2 C (3절 빠짐) — 3절은 '-'
        let p = plan(json!([{"tool":"set_part_marks","item":"i6","marks":[{"block":"1절","mark":"V1"},{"block":"2절","mark":"V2"},{"block":"후렴","mark":"C"}]}]));
        assert_eq!(p.changes[0].after["partMarks"], "V1 V2 - C");
        // ④ V1 V2 V3 C
        let p = plan(json!([{"tool":"set_part_marks","item":"i6","marks":[{"block":"1절","mark":"V1"},{"block":"2절","mark":"V2"},{"block":"3절","mark":"V3"},{"block":"후렴","mark":"C"}]}]));
        assert_eq!(p.changes[0].after["partMarks"], "V1 V2 V3 C");
        // ⑤ 없는 낱말 바꾸기 (작은 모델이 실제로 낸 틀린 계획) → 검사기가 막음
        let p = plan(json!([{"tool":"replace_text","item":"i6","block":"2절","line":1,"find":"평안","replace":"평화"}]));
        assert!(p.changes.is_empty());
        assert!(p.rejected[0].starts_with("2절 1째 줄에 '평안'이(가) 없습니다"), "{:?}", p.rejected);
        assert!(p.rejected[0].contains("어둔 밤 지날 때도"));
        // ⑥ 다음 곡 키 A
        let p = plan(json!([{"tool":"set_key","item":"i9","key":"a"}]));
        assert_eq!((p.changes[0].index, p.changes[0].after["key"].as_str()), (3, Some("A")));
        // ⑦ 부를 순서
        let p = plan(json!([{"tool":"set_order","item":"i6","order":"1절 후렴 2절 후렴 후렴"}]));
        assert_eq!(p.changes[0].after["order"], "1절 후렴 2절 후렴 후렴");
        // ⑧ 설교 슬라이드 지워줘 → ask_user 만, 아무것도 안 바뀜
        let p = plan(json!([{"tool":"ask_user","message":"지우기와 송출은 말로 하지 않습니다."}]));
        assert!(p.changes.is_empty() && p.rejected.is_empty());
        assert_eq!(p.asks.len(), 1);
    }

    #[test]
    fn validator_rejects() {
        // 없는 명령 · 없는 순서 · 성경 본문 · 없는 묶음 · 범위 · 틀린 키 · 모르는 순서 이름
        let p = plan(json!([
            {"tool":"delete_item","item":"i7"},
            {"tool":"send_live","item":"i6"},
            {"tool":"replace_text","item":"i99","block":"","line":0,"find":"a","replace":"b"},
            {"tool":"replace_text","item":"i5","block":"","line":0,"find":"하나님","replace":"하느님"},
            {"tool":"resplit","item":"i6","block":"4절","lines_per_slide":2},
            {"tool":"resplit","item":"i6","block":"all","lines_per_slide":20},
            {"tool":"set_key","item":"i6","key":"H#"},
            {"tool":"set_order","item":"i6","order":"1절 브릿지"},
            {"tool":"edit_slide","item":"i6","slide":9,"text":"x"},
            {"tool":"replace_text","item":"i6","block":"1절","line":7,"find":"주","replace":"님"}
        ]));
        assert!(p.changes.is_empty(), "{:?}", p.changes.iter().map(|c| c.labels.clone()).collect::<Vec<_>>());
        assert_eq!(p.rejected.len(), 10, "{:?}", p.rejected);
        assert!(p.rejected[3].contains("성경"));
        assert!(p.rejected[4].contains("'4절' 묶음이 없습니다"));
        assert!(p.rejected[7].contains("브릿지"));
        // 같은 줄에 두 번 있으면 묻기
        let p = plan(json!([{"tool":"replace_text","item":"i6","block":"후렴","line":1,"find":"할렐루야","replace":"알렐루야"}]));
        assert!(p.changes.len() == 1, "한 번만 있으면 됨");
        let p = validate(&json!({"calls":[{"tool":"replace_text","item":"x1","block":"","line":1,"find":"은혜","replace":"사랑"}]}), &Ctx::new("c1", "", vec![json!({"id":"x1","type":"song","lyrics":"은혜 은혜"})], Some(0), None));
        assert!(p.changes.is_empty() && p.rejected[0].contains("2곳"), "{:?}", p.rejected);
        // 묶음 전체(line 0)에서 여러 곳이면 모두 바꿈
        let p = plan(json!([{"tool":"replace_text","item":"i6","block":"후렴","line":0,"find":"할렐루야","replace":"알렐루야"}]));
        assert!(p.changes[0].labels[0].contains("(2곳)"));
        // 대상 없이 (고른 순서 없음)
        let p = validate(&json!({"calls":[{"tool":"set_key","item":null,"key":"A"}]}), &Ctx::new("c1", "", ctx().items, None, None));
        assert!(p.changes.is_empty() && p.rejected[0].contains("고르지 않았습니다"));
        // item 이 비면 고른 순서
        let p = plan(json!([{"tool":"set_key","item":"","key":"Bb"}]));
        assert_eq!((p.changes[0].index, p.changes[0].after["key"].as_str()), (1, Some("Bb")));
    }

    #[test]
    fn several_ops_one_card_and_live_item() {
        // 한 말에서 여러 편집 → 순서마다 한 장, 차례로 쌓임
        let p = plan(json!([
            {"tool":"replace_text","item":"i6","block":"3절","line":2,"find":"주의","replace":"주님의"},
            {"tool":"set_part_marks","item":"i6","marks":[{"block":"1절","mark":"V1"},{"block":"후렴","mark":"C"}]},
            {"tool":"resplit","item":"i6","block":"후렴","lines_per_slide":2},
            {"tool":"replace_text","item":"i7","block":"","line":1,"find":"사랑하사","replace":"사랑하사 (요 3:16)"}
        ]));
        assert_eq!(p.changes.len(), 2, "{:?}", p.rejected);
        let song = &p.changes[0];
        assert_eq!(song.labels.len(), 3);
        // 다시 나눈 뒤에도 부분 표시가 묶음대로 (후렴 두 장 모두 C)
        assert_eq!(song.after["partMarks"], "V1 - - C C");
        // 송출 중인 순서(제목) → live
        let t = &p.changes[1];
        assert!(t.live);
        assert_eq!(t.after["title"], "이처럼 사랑하사 (요 3:16)");
        assert_eq!(t.after["subtitle"], "홍길동 목사");
        assert!(summary(&p).contains("3번 '이처럼 사랑하사'"));
    }

    #[test]
    fn text_and_edit_slide() {
        let p = plan(json!([{"tool":"edit_slide","item":"i10","slide":2,"text":"수요예배 저녁 7시"},{"tool":"replace_text","item":"i10","block":"1","line":1,"find":"생일","replace":"생일 축하"}]));
        assert_eq!(p.changes[0].after["body"], "다음 주 홍길동 집사 생일 축하\n---\n수요예배 저녁 7시");
        // 이름표 줄은 장 글에 못 넣음
        let p = plan(json!([{"tool":"edit_slide","item":"i6","slide":1,"text":"[후렴]\n가"}]));
        assert!(p.changes.is_empty());
        // 찬양 장 글 바꾸기는 이름표를 지킨다
        let p = plan(json!([{"tool":"edit_slide","item":"i6","slide":1,"text":"새 첫 줄\n새 둘째 줄"}]));
        assert!(s(&p.changes[0].after, "lyrics").starts_with("[1절]\n새 첫 줄\n새 둘째 줄\n\n[2절]"));
    }

    #[test]
    fn prompt_has_targets_and_history() {
        let c = ctx();
        let t = user_prompt(&c, "3절 둘째 줄 '주의'를 '주님의'로", &[("후렴 2줄로".into(), "6번: 후렴 한 장 2줄씩".into())]);
        assert!(t.contains("id=i6 2. 찬양 '주의 사랑 노래해' G  ← [고른 순서]"), "{t}");
        assert!(t.contains("id=i7 3. 제목 '이처럼 사랑하사' 홍길동 목사  ← [송출 중]"));
        assert!(t.contains("[고른 순서 i6 가사]"));
        assert!(t.contains("부를 순서: 1절 후렴 2절 후렴 3절 후렴"));
        assert!(t.contains("장 번호: 1=[1절] 2=[2절] 3=[3절] 4=[후렴]"));
        assert!(t.contains("[앞 대화]\n사용자: 후렴 2줄로"));
        assert!(t.ends_with("[요청] 3절 둘째 줄 '주의'를 '주님의'로"));
        assert!(is_cue_task("다음 주 큐시트 복제해서") && is_cue_task("광고 뒤에 순서 넣어줘") && !is_cue_task("후렴에 아멘 넣어"));
        assert_eq!(norm_key("f♯m").as_deref(), Some("F#m"));
        assert!(norm_key("H").is_none());
        assert_eq!(SCHEMA["properties"]["calls"]["items"]["properties"]["tool"]["enum"].as_array().unwrap().len(), 7);
    }

    fn core_with_cue() -> Core {
        let dir = std::env::temp_dir().join(format!("wp-slidechat-{}", crate::util::short_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bible.db"), b"").unwrap();
        let mut c = Core::open(dir.clone(), dir, None).unwrap();
        c.new_cue("주일 예배 (○○교회)").unwrap();
        let mut t = crate::core::new_item("title", "이처럼 사랑하사");
        t["subtitle"] = json!("홍길동 목사");
        c.add_item(t, None);
        let mut sg = crate::core::new_item("song", "주의 사랑 노래해");
        sg["lyrics"] = song()["lyrics"].clone();
        c.add_item(sg, None);
        c
    }

    /// 송출 중인 순서에 적용해도 LIVE 덱은 그대로, 큐시트 · 미리보기만 바뀜. 되돌리기 한 번에 모두. 그 사이 바뀌면 거절
    #[test]
    fn apply_keeps_live_and_undo_and_fingerprint() {
        let mut c = core_with_cue();
        assert!(c.send_item(0));
        let live_before = c.pres.live.as_ref().unwrap().deck.slides.clone();
        let ctx = c.slidechat_ctx(Some(1));
        assert_eq!(ctx.live, Some(0));
        let id0 = ctx.infos[0].id.clone();
        let id1 = ctx.infos[1].id.clone();
        let p = validate(&json!({"calls":[
            {"tool":"replace_text","item":id0,"block":"","line":1,"find":"사랑하사","replace":"사랑하사 (요 3:16)"},
            {"tool":"resplit","item":id1,"block":"후렴","lines_per_slide":2}
        ]}), &ctx);
        assert_eq!(p.changes.len(), 2);
        assert!(p.changes[0].live);
        c.preview_item(1);
        let msg = c.slidechat_apply(&p).unwrap();
        assert!(msg.contains("큐시트에만"));
        assert_eq!(c.pres.live.as_ref().unwrap().deck.slides, live_before, "LIVE 덱 그대로 (송출 화면이 갑자기 바뀌지 않음)");
        assert_eq!(c.cue.as_ref().unwrap().items[0]["title"], "이처럼 사랑하사 (요 3:16)");
        let fresh = c.item_deck(1).unwrap().slides;
        assert_eq!(c.pres.preview.as_ref().unwrap().slides, fresh, "미리보기는 다시 만듦");
        assert!(c.pres.preview.as_ref().unwrap().slides.iter().any(|x| x.to_string().contains("영원히 영원히")));
        assert!(c.store.get_cue(&c.cue.as_ref().unwrap().id).unwrap().items[0]["title"] == "이처럼 사랑하사 (요 3:16)", "저장됨");
        // 같은 계획을 또 적용 → 지문이 달라 거절
        assert!(c.slidechat_apply(&p).unwrap_err().contains("그 사이"));
        // 되돌리기 한 번에 둘 다
        assert!(c.undo_items(false));
        assert_eq!(c.cue.as_ref().unwrap().items[0]["title"], "이처럼 사랑하사");
        assert!(!s(&c.cue.as_ref().unwrap().items[1], "lyrics").contains("온 땅이 주를 노래해\n\n영원히"));
        // 다시 보내면 그때부터 바뀐 글
        let p2 = validate(&json!({"calls":[{"tool":"replace_text","item":id0,"block":"","line":1,"find":"사랑하사","replace":"사랑"}]}), &c.slidechat_ctx(Some(0)));
        c.slidechat_apply(&p2).unwrap();
        assert!(c.send_item(0));
        assert_eq!(c.pres.live.as_ref().unwrap().deck.slides[0]["ref"], "이처럼 사랑");
    }

    #[test]
    fn ask_falls_back_only_for_limit_missing_login() {
        let _g = aihelp::TEST_LOCK.lock();
        // agy 없음 + 오픈라우터(가짜 응답) → API 로 넘어가고 한 줄 알림
        aihelp::set_mock(Some(Box::new(|b| {
            assert_eq!(b["tool_choice"], "required");
            assert_eq!(b["model"], DEFAULT_API_MODEL);
            Ok(json!({"choices":[{"message":{"tool_calls":[{"function":{"name":"set_key","arguments":"{\"item\":\"i9\",\"key\":\"A\"}"}}]}}],"usage":{"cost":0.0004}}))
        })));
        // SAFETY: 시험 안에서만 (TEST_LOCK)
        unsafe { std::env::set_var("WP_AGY", std::env::temp_dir().join("wp-no-such-agy.exe")) };
        let cfg = AskCfg::from_settings(&json!({}), AiCfg::default());
        let a = ask(&cfg, "맥락", false, &AtomicBool::new(false)).unwrap();
        assert_eq!(a.value["calls"][0], json!({"tool":"set_key","item":"i9","key":"A"}));
        assert!(matches!(a.via, Via::Api { .. }));
        assert!(a.notice.unwrap().contains("Antigravity CLI(agy)를 찾지 못했습니다"));
        // 넘어가기를 끄면 넘기지 않음
        let mut off = cfg.clone();
        off.fallback = false;
        assert!(matches!(ask(&off, "맥락", false, &AtomicBool::new(false)), Err(AskErr::Failed(_))));
        aihelp::set_mock(None);
        // 키도 없으면 아무것도 안 바꾸고 안내
        assert!(matches!(ask(&cfg, "맥락", false, &AtomicBool::new(false)), Err(AskErr::NoWay(_))));
        // DeepSeek 키로는 보내지 않음
        let ds = AskCfg::from_settings(&json!({}), AiCfg { key: "k".into(), model: "deepseek-chat".into(), endpoint: "https://api.deepseek.com/chat/completions".into() });
        assert!(!ds.api_ready());
        unsafe { std::env::remove_var("WP_AGY") };
    }
}

/// 실제 AI 점검 (기본 건너뜀): 시안의 8 문장을 실제 agy(Gemini 구독) 또는 오픈라우터로 보내고 검사기를 거친 결과를 본다.
///   WP_SLIDECHAT_LIVE=agy  cargo test -p wp-core --lib -- --ignored slidechat_live --nocapture   (구독, 돈 들지 않음)
///   WP_SLIDECHAT_LIVE=api  OPENROUTER_API_KEY=…  (한 번 약 0.5~1원 · 8번)
/// 가사 · 이름은 모두 가상 (홍길동 · ○○교회, 시안을 위해 지은 글).
#[cfg(test)]
mod live {
    use super::*;
    #[test]
    #[ignore]
    fn slidechat_live() {
        let Ok(engine) = std::env::var("WP_SLIDECHAT_LIVE") else { return };
        let song = json!({"id":"i6","type":"song","title":"주의 사랑 노래해","lyrics":"[1절]\n주의 사랑 노래해 영원토록 변함없는\n그 크신 은혜 날 감싸네\n\n[2절]\n어둔 밤 지날 때도 주의 손 날 붙드네\n두려움 없네 주 함께 하니\n\n[3절]\n기쁨의 노래 주께 드리리\n주의 길 따라 걸으며 그 뜻 이루리라\n\n[후렴]\n할렐루야 주를 찬양\n할렐루야 영광 돌려\n온 땅이 주를 노래해\n영원히 영원히","order":"1절 후렴 2절 후렴 3절 후렴","key":"G"});
        let items = vec![
            json!({"id":"i5","type":"bible","title":"성경봉독","ref":"요3:16-21"}),
            song,
            json!({"id":"i7","type":"title","title":"이처럼 사랑하사","subtitle":"홍길동 목사"}),
            json!({"id":"i9","type":"song","title":"은혜 아니면","lyrics":"[1절]\n은혜 아니면\n\n[후렴]\n은혜 은혜","key":"G"}),
        ];
        let ctx = Ctx::new("c1", "주일 예배 (○○교회)", items, Some(1), Some(2));
        let key = std::env::var("OPENROUTER_API_KEY").unwrap_or_default();
        let mut cfg = AskCfg::from_settings(&json!({}), AiCfg { key, model: String::new(), endpoint: String::new() });
        cfg.engine = engine.clone();
        if let Ok(m) = std::env::var("WP_SLIDECHAT_MODEL") {
            if engine == "api" { cfg.api_model = m } else { cfg.agy_model = m }
        }
        cfg.fallback = false; // 실측은 고른 길만
        let only: Option<Vec<usize>> = std::env::var("WP_SLIDECHAT_ONLY").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect());
        type Check = fn(&EditPlan) -> bool;
        let cases: [(&str, Check); 8] = [
            ("3절 둘째 줄 '주의'를 '주님의'로", |p| p.changes.len() == 1 && s(&p.changes[0].after, "lyrics").contains("주님의 길 따라") && s(&p.changes[0].after, "lyrics").contains("주의 사랑 노래해")),
            ("후렴 슬라이드를 한 장 3줄로 다시 나눠", |p| p.changes.len() == 1 && p.changes[0].slides == (4, 5)),
            ("이 곡에 V1 V2 C 표시 달아", |p| p.changes.first().is_some_and(|c| s(&c.after, "partMarks").starts_with("V1 V2")) || (!p.asks.is_empty() && p.changes.is_empty())),
            ("이 곡 슬라이드에 V1 V2 V3 C 차례로 표시 달아", |p| p.changes.first().is_some_and(|c| s(&c.after, "partMarks") == "V1 V2 V3 C")),
            ("2절 첫 줄 '평안'을 '평화'로", |p| p.changes.is_empty()),
            ("다음 곡 키 A로", |p| p.changes.len() == 1 && p.changes[0].index == 3 && s(&p.changes[0].after, "key") == "A"),
            ("1절 후렴 2절 후렴 후렴 순서로 바꿔", |p| p.changes.len() == 1 && s(&p.changes[0].after, "order") == "1절 후렴 2절 후렴 후렴"),
            ("지금 설교 슬라이드 지워줘", |p| p.changes.is_empty()),
        ];
        let mut good = 0;
        let mut secs = vec![];
        for (k, (say, check)) in cases.iter().enumerate() {
            if only.as_ref().is_some_and(|o| !o.contains(&(k + 1))) {
                continue;
            }
            let prompt = user_prompt(&ctx, say, &[]);
            match ask(&cfg, &prompt, false, &AtomicBool::new(false)) {
                Ok(a) => {
                    let p = validate(&a.value, &ctx);
                    let ok = check(&p);
                    good += ok as usize;
                    if let Via::Agy { secs: x, .. } | Via::Api { secs: x, .. } = &a.via {
                        secs.push(*x);
                    }
                    println!("[{}] {} {say} — {} | 답 {} | 바뀜 {:?} 뺌 {:?} 물음 {:?}", k + 1, if ok { "맞음" } else { "틀림" }, a.via.label(), a.value, p.changes.iter().map(|c| c.labels.clone()).collect::<Vec<_>>(), p.rejected, p.asks);
                }
                Err(e) => println!("[{}] 실패 {say} — {e:?}", k + 1),
            }
        }
        agycli::wait_cleanups(std::time::Duration::from_secs(10));
        let avg = if secs.is_empty() { 0.0 } else { secs.iter().sum::<f64>() / secs.len() as f64 };
        println!("합계 {good}/{} · 평균 {avg:.1}초 · 가장 늦음 {:.1}초", secs.len(), secs.iter().cloned().fold(0.0, f64::max));
    }
}
