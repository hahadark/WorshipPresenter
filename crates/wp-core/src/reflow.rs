//! 성경 '긴 절 끊기'(줄 단위 넘기기)와 '단어 바꾸기'. 둘 다 띄울 때만 적용하고 원문(DB · 큐시트)은 바꾸지 않는다.
//!
//! - 긴 절 끊기: 설정 `split.lines` { main: 0~4, overlay: 0~4 } (0 = 끔) · `split.noOrphan`.
//!   절 묶음(분할: 자동은 한 절씩, 2~4절씩은 그만큼)을 화면 줄 수대로 장으로 나눈다. 낱말 중간에서는 끊지 않는다.
//! - 넘기기 기준은 예배당 화면: 묶음(Deck)의 장 = 예배당 장. 방송 화면이 다르면 그 장에 `alt.overlay` 로 붙는다
//!   (예배당 장의 첫 글자가 있는 방송 장).
//! - 예배당 장의 글이 방송 장 하나보다 많으면(방송이 더 잘게 끊긴 경우) 그 예배당 장을 방송 장 수만큼 되풀이하고
//!   `sub` [몇째, 모두] 를 단다. 그래서 F6 이 방송 장부터 하나씩 넘기고, 다 넘기면 다음 예배당 장으로 간다.
//!   되풀이한 장은 `repeat` 로 알아본다 (절 목록 · PPT 내보내기 · 편집기에서는 뺀다).
//! - 단어 바꾸기: 설정 `wordReplace` { on, rules: [{ on, from, to, targets: ["bible"|"song"|"notice"], screen: "all"|"main"|"overlay" }] }

use crate::measure::{chain_for, fits_at};
use crate::slides::{self, SplitOpts};
use serde_json::{json, Value};

pub const MAX_LINES: usize = 4;

/// (예배당, 방송) 줄 수. 0 = 끔
pub fn lines(s: &Value) -> (usize, usize) {
    let g = |k: &str| (s["split"]["lines"][k].as_u64().unwrap_or(0) as usize).min(MAX_LINES);
    (g("main"), g("overlay"))
}

pub fn no_orphan(s: &Value) -> bool {
    s["split"]["noOrphan"].as_bool().unwrap_or(true)
}

// ---------------- 단어 바꾸기 ----------------

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub on: bool,
    pub from: String,
    pub to: String,
    pub bible: bool,
    pub song: bool,
    pub notice: bool,
    /// "all" · "main" · "overlay"
    pub screen: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Bible,
    Song,
    Notice,
}

impl Rule {
    pub fn new() -> Rule {
        Rule { on: true, from: String::new(), to: String::new(), bible: true, song: false, notice: false, screen: "all".into() }
    }
    fn applies(&self, t: Target, overlay: bool) -> bool {
        let target = match t {
            Target::Bible => self.bible,
            Target::Song => self.song,
            Target::Notice => self.notice,
        };
        self.on && !self.from.is_empty() && target && match self.screen.as_str() {
            "main" => !overlay,
            "overlay" => overlay,
            _ => true,
        }
    }
    pub fn to_json(&self) -> Value {
        let targets: Vec<&str> = [(self.bible, "bible"), (self.song, "song"), (self.notice, "notice")].iter().filter(|x| x.0).map(|x| x.1).collect();
        json!({ "on": self.on, "from": self.from, "to": self.to, "targets": targets, "screen": self.screen })
    }
    pub fn from_json(v: &Value) -> Rule {
        let has = |k: &str| v["targets"].as_array().is_some_and(|a| a.iter().any(|x| x == k));
        let cut = |k: &str| v[k].as_str().unwrap_or("").chars().take(100).collect::<String>();
        let screen = match v["screen"].as_str() { Some(s @ ("main" | "overlay")) => s, _ => "all" };
        Rule { on: v["on"].as_bool().unwrap_or(true), from: cut("from"), to: cut("to"), bible: has("bible"), song: has("song"), notice: has("notice"), screen: screen.into() }
    }
}

/// 저장해 둔 것 (켬 여부, 규칙들)
pub fn stored(s: &Value) -> (bool, Vec<Rule>) {
    let w = &s["wordReplace"];
    (w["on"].as_bool().unwrap_or(false), w["rules"].as_array().into_iter().flatten().take(500).map(Rule::from_json).collect())
}

pub fn store(s: &mut Value, on: bool, rules: &[Rule]) {
    s["wordReplace"] = json!({ "on": on, "rules": rules.iter().filter(|r| !r.from.is_empty()).map(Rule::to_json).collect::<Vec<_>>() });
}

const FORMAT: &str = "worshippresenter-words";

/// 내보내기 파일
pub fn export(rules: &[Rule]) -> String {
    serde_json::to_string_pretty(&json!({ "format": FORMAT, "rules": rules.iter().filter(|r| !r.from.is_empty()).map(Rule::to_json).collect::<Vec<_>>() })).unwrap_or_default()
}

pub fn import(text: &str) -> Result<Vec<Rule>, String> {
    let bad = || crate::i18n::tr("단어 바꾸기 파일이 아닙니다.").to_string();
    if text.len() > 1024 * 1024 {
        return Err(bad());
    }
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad())?;
    if v["format"] != FORMAT {
        return Err(bad());
    }
    Ok(v["rules"].as_array().ok_or_else(bad)?.iter().take(500).map(Rule::from_json).filter(|r| !r.from.is_empty()).collect())
}

/// 지금 적용할 규칙 (끄면 없음)
fn active(s: &Value) -> Vec<Rule> {
    let (on, rules) = stored(s);
    if on { rules.into_iter().filter(|r| r.on && !r.from.is_empty()).collect() } else { vec![] }
}

/// 위에서부터 차례로 바꾼다
pub fn replace(text: &str, rules: &[Rule], t: Target, overlay: bool) -> String {
    let mut out = text.to_string();
    for r in rules.iter().filter(|r| r.applies(t, overlay)) {
        if out.contains(&r.from) {
            out = out.replace(&r.from, &r.to);
        }
    }
    out
}

/// '시험해 보기': (조각, 바뀐 곳인가)
pub fn preview_marks(text: &str, rules: &[Rule], t: Target, overlay: bool) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = vec![(text.to_string(), false)];
    for r in rules.iter().filter(|r| r.applies(t, overlay)) {
        let mut next = vec![];
        for (s, marked) in parts {
            if !s.contains(&r.from) {
                next.push((s, marked));
                continue;
            }
            for (i, piece) in s.split(r.from.as_str()).enumerate() {
                if i > 0 {
                    next.push((r.to.clone(), true));
                }
                if !piece.is_empty() {
                    next.push((piece.to_string(), marked));
                }
            }
        }
        parts = next;
    }
    parts.retain(|p| !p.0.is_empty());
    parts
}

/// 슬라이드의 보이는 글을 바꾼다
fn replace_slide(slide: &mut Value, rules: &[Rule], t: Target, overlay: bool) {
    let fix = |v: &mut Value| {
        if let Some(s) = v.as_str() {
            let r = replace(s, rules, t, overlay);
            if r != s {
                *v = json!(r);
            }
        }
    };
    if let Some(parts) = slide.get_mut("parts").and_then(|p| p.as_array_mut()) {
        for p in parts {
            if let Some(v) = p.get_mut("text") {
                fix(v);
            }
        }
    }
    for k in ["caption", "subtitle"] {
        if let Some(v) = slide.get_mut(k) {
            fix(v);
        }
    }
    if slide["kind"] == "title" {
        if let Some(v) = slide.get_mut("ref") {
            fix(v);
        }
    }
}

/// 가사 · 공지 · 제목 장에 단어 바꾸기. 방송이 다르면 `alt.overlay` 를 붙인다
pub fn text_slides(s: &Value, item_type: &str, slides: &mut [Value]) {
    let rules = active(s);
    if rules.is_empty() {
        return;
    }
    let t = if matches!(item_type, "song" | "hymn") { Target::Song } else { Target::Notice };
    for slide in slides {
        let mut over = slide.clone();
        replace_slide(slide, &rules, t, false);
        replace_slide(&mut over, &rules, t, true);
        set_alt(slide, over);
    }
}

fn set_alt(slide: &mut Value, mut over: Value) {
    if let Some(o) = over.as_object_mut() {
        o.remove("alt");
    }
    let mut base = slide.clone();
    if let Some(o) = base.as_object_mut() {
        o.remove("alt");
    }
    if base != over {
        slide["alt"] = json!({ "overlay": over });
    }
}

/// 출력으로 보낼 장: 그 화면 것만, 넘기기용 칸(`alt` · `sub`)은 뺀다.
/// 방송 장만 넘어갈 때 예배당 것은 글자 하나 안 바뀌므로 예배당 화면은 다시 그리지 않는다
pub fn payload(slide: &Value, overlay: bool) -> Value {
    let mut s = for_screen(slide, overlay).clone();
    if let Some(o) = s.as_object_mut() {
        o.remove("alt");
        o.remove("sub");
    }
    s
}

/// 그 화면이 그릴 장
pub fn for_screen(slide: &Value, overlay: bool) -> &Value {
    match slide.get("alt").and_then(|a| a.get("overlay")) {
        Some(x) if overlay => x,
        _ => slide,
    }
}

/// 앞 걸음과 같은 예배당 장 (방송 장만 넘어간 걸음)
pub fn repeat(slide: &Value) -> bool {
    slide["sub"][0].as_u64().is_some_and(|i| i > 1)
}

/// 지금 읽는 글이 있는 장: 방송 장부터 넘기는 중이면 방송 장, 아니면 예배당 장
pub fn reading(slide: &Value) -> &Value {
    for_screen(slide, slide["sub"].is_array())
}

/// '방송 2/3' — 이 예배당 장에서 몇째 방송 장인가 (한 장이면 없음)
pub fn sub_label(slide: &Value) -> Option<String> {
    let (i, n) = (slide["sub"][0].as_u64()?, slide["sub"][1].as_u64()?);
    Some(crate::i18n::tr_args("방송 {1}/{2}", &[&i, &n]))
}

// ---------------- 긴 절 끊기 ----------------

struct Word {
    part: usize,
    text: String,
    /// 이 낱말 앞에서 반드시 줄을 바꾼다 (절마다 줄바꿈 · 내어쓰기)
    brk: bool,
}

fn num(v: &Value, d: f32) -> f32 {
    v.as_f64().map(|x| x as f32).unwrap_or(d)
}

/// 낱말들을 화면 폭에 맞춰 줄로 (템플릿의 정한 글자 크기 기준). 줄 = 낱말 번호 범위
fn wrap(words: &[Word], parts: &[Value], t: &Value) -> Vec<std::ops::Range<usize>> {
    let tw = num(&t["width"], 1920.0);
    let safe = tw * num(&t["safeArea"], 0.0) / 100.0;
    let mut w = tw - 2.0 * safe - num(&t["padding"]["left"], 160.0) - num(&t["padding"]["right"], 160.0);
    if t["box"]["enabled"].as_bool().unwrap_or(false) {
        w -= 2.0 * num(&t["box"]["padding"], 32.0);
    }
    let size = num(&t["font"]["size"], 72.0);
    let letter = num(&t["font"]["letterSpacing"], 0.0);
    let family = t["font"]["family"].as_str().unwrap_or("Malgun Gothic");
    let chain = chain_for(family, num(&t["font"]["weight"], 500.0) as u16);
    let bold = chain_for(family, 700);
    let space = chain.width(" ", size, letter);
    // 나뉜 절에 붙는 ' …' 자리를 비워 둔다 (그 자리 때문에 한 줄이 더 늘지 않게)
    let room = (w - chain.width(" …", size, letter)).max(size);
    let show_num = t["verseNumbers"]["show"].as_bool().unwrap_or(true);
    let ns = size * num(&t["verseNumbers"]["scale"], 0.6);
    let mut out = vec![];
    let (mut start, mut used) = (0usize, 0.0f32);
    for (i, word) in words.iter().enumerate() {
        let mut ww = chain.width(&word.text, size, letter);
        if show_num && (i == 0 || words[i - 1].part != word.part) {
            ww += bold.width(&parts[word.part]["verse"].to_string(), ns, letter) + 0.25 * ns;
        }
        let add = if i == start { ww } else { space + ww };
        if i > start && (word.brk || used + add > room) {
            out.push(start..i);
            start = i;
            used = ww;
        } else {
            used += add;
        }
    }
    if start < words.len() {
        out.push(start..words.len());
    }
    out
}

/// 줄들을 n 줄씩 장으로. 마지막 장이 한 줄이면 앞 장에서 한 줄을 넘겨 준다
fn group_lines(total: usize, n: usize, no_orphan: bool) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = (0..total).step_by(n.max(1)).map(|a| a..(a + n).min(total)).collect();
    if no_orphan && n >= 2 && out.len() >= 2 {
        let last = out.len() - 1;
        if out[last].len() == 1 && out[last - 1].len() >= 2 {
            out[last - 1].end -= 1;
            out[last].start -= 1;
        }
    }
    out
}

/// 절 묶음 하나 → n 줄 장들
fn page_group(book: &str, title: &str, ver: &str, group: &[Value], t: &Value, n: usize, orphan: bool) -> Vec<Value> {
    let newline = t["verseBreak"].as_bool().unwrap_or(false) || t["align"] == "hanging";
    let words: Vec<Word> = group
        .iter()
        .enumerate()
        .flat_map(|(pi, p)| p["text"].as_str().unwrap_or("").split_whitespace().enumerate().map(move |(k, w)| Word { part: pi, text: w.to_string(), brk: newline && k == 0 }).collect::<Vec<_>>())
        .collect();
    let mk = |parts: Vec<Value>| json!({ "kind": "bible", "ref": slides::ref_label(book, &parts), "parts": parts, "title": title });
    if words.is_empty() {
        return vec![mk(group.to_vec())];
    }
    let rows = wrap(&words, group, t);
    let smallest = if t["font"]["autoFit"].as_bool().unwrap_or(true) { num(&t["font"]["minSize"], 44.0) } else { num(&t["font"]["size"], 72.0) };
    let mut n = n.clamp(1, MAX_LINES);
    loop {
        // 장마다 낱말 범위
        let ranges: Vec<std::ops::Range<usize>> = group_lines(rows.len(), n, orphan).into_iter().map(|g| rows[g.start].start..rows[g.end - 1].end).collect();
        // 절마다 몇 장에 걸치는가
        let spans: Vec<Vec<usize>> = (0..group.len()).map(|pi| (0..ranges.len()).filter(|&k| ranges[k].clone().any(|i| words[i].part == pi)).collect()).collect();
        let pages: Vec<Value> = ranges
            .iter()
            .enumerate()
            .map(|(k, r)| {
                let parts: Vec<Value> = (0..group.len())
                    .filter(|pi| spans[*pi].contains(&k))
                    .map(|pi| {
                        let mut q = group[pi].clone();
                        q["text"] = json!(r.clone().filter(|&i| words[i].part == pi).map(|i| words[i].text.as_str()).collect::<Vec<_>>().join(" "));
                        let at = spans[pi].iter().position(|x| *x == k).unwrap_or(0);
                        if spans[pi].len() > 1 {
                            q["partIndex"] = json!(at + 1);
                            q["partCount"] = json!(spans[pi].len());
                        }
                        if at > 0 {
                            q["heading"] = json!("");
                        }
                        if at + 1 < spans[pi].len() {
                            if let Some(o) = q.as_object_mut() {
                                o.remove("text2");
                            }
                        }
                        q
                    })
                    .collect();
                mk(parts)
            })
            .collect();
        // 글꼴이 커서 n 줄이 칸 높이에 안 들어가면 줄 수를 줄인다
        if n == 1 || pages.iter().all(|s| fits_at(s, t, smallest, ver)) {
            return pages;
        }
        n -= 1;
    }
}

fn paged(passage: &Value, opts: &SplitOpts, t: &Value, n: usize, orphan: bool, rules: &[Rule], overlay: bool) -> Vec<Value> {
    let book = passage["book"]["name"].as_str().unwrap_or("");
    let title = passage["title"].as_str().unwrap_or("");
    let ver = passage["versionName"].as_str().unwrap_or("");
    let mut parts = slides::bible_parts(passage);
    for p in &mut parts {
        if let Some(s) = p["text"].as_str() {
            p["text"] = json!(replace(s, rules, Target::Bible, overlay));
        }
    }
    let size = if opts.mode == "count" { opts.count.max(1) } else { 1 };
    parts.chunks(size).flat_map(|g| page_group(book, title, ver, g, t, n, orphan)).collect()
}

fn parts(page: &Value) -> impl Iterator<Item = &Value> {
    page["parts"].as_array().into_iter().flatten()
}

/// 성경 본문 → 넘기는 걸음들. `opts` 의 템플릿은 [예배당, 방송]. 큐시트 순서면 꾸미기 · 건너뛰기를 예배당 장에 한다
pub fn bible_slides(settings: &Value, passage: &Value, opts: &SplitOpts, item: Option<&Value>) -> Vec<Value> {
    let pages = bible_pages(settings, passage, opts);
    spread(match item {
        Some(it) => crate::slideedit::decorate(it, pages, false),
        None => pages,
    })
}

/// 성경 본문 → 예배당 장. 방송이 다르면 그 장이 떠 있는 동안 보일 방송 장들을 `over` 에 담는다
fn bible_pages(settings: &Value, passage: &Value, opts: &SplitOpts) -> Vec<Value> {
    let (main_n, over_n) = lines(settings);
    let rules = active(settings);
    if main_n == 0 && over_n == 0 && rules.is_empty() {
        return slides::build_bible(passage, opts);
    }
    let orphan = no_orphan(settings);
    let tpl = |i: usize| opts.templates.get(i).or(opts.templates.first()).cloned().unwrap_or(Value::Null);
    let mut over: Option<Vec<Value>> = None;
    let mut hall = if main_n > 0 {
        paged(passage, opts, &tpl(0), main_n, orphan, &rules, false)
    } else {
        // 방송만 끊을 때 예배당 장은 예배당 템플릿에만 맞춘다
        let o = SplitOpts { mode: opts.mode.clone(), count: opts.count, templates: if over_n > 0 { vec![tpl(0)] } else { opts.templates.clone() } };
        let mut hall = slides::build_bible(passage, &o);
        if over_n == 0 {
            over = Some(hall.clone());
        }
        hall.iter_mut().for_each(|s| replace_slide(s, &rules, Target::Bible, false));
        hall
    };
    if over_n > 0 {
        let over = paged(passage, opts, &tpl(1), over_n, orphan, &rules, true);
        let shows = match_pages(&hall, &over);
        for (page, show) in hall.iter_mut().zip(shows) {
            page["over"] = json!(show.into_iter().map(|k| over[k].clone()).collect::<Vec<_>>());
        }
    } else if !rules.is_empty() {
        // 방송은 단어 규칙만 다르다: 장 나눔은 예배당과 같게
        let over = match over {
            Some(mut v) => {
                v.iter_mut().for_each(|s| replace_slide(s, &rules, Target::Bible, true));
                v
            }
            None => same_split(&hall, passage, &rules),
        };
        for (page, o) in hall.iter_mut().zip(over) {
            page["over"] = json!([o]);
        }
    }
    hall
}

/// 방송 장이 붙은 예배당 장을 넘기는 걸음으로 편다. 그 장의 꾸미기 · 배경은 방송 장에도 똑같이 들어간다
pub fn spread(pages: Vec<Value>) -> Vec<Value> {
    let mut out = vec![];
    for mut page in pages {
        let Some(Value::Array(over)) = page.as_object_mut().and_then(|o| o.remove("over")) else {
            out.push(page);
            continue;
        };
        let n = over.len();
        for (i, text) in over.into_iter().enumerate() {
            let (mut s, mut o) = (page.clone(), page.clone());
            for k in ["ref", "parts"] {
                o[k] = text[k].clone();
            }
            set_alt(&mut s, o);
            if n > 1 {
                s["sub"] = json!([i + 1, n]);
            }
            out.push(s);
        }
    }
    out
}

/// `spread` 의 반대: k 번째 걸음이 든 예배당 장 하나 (방송 장들은 다시 `over` 에). 바구니에 한 장만 담을 때
pub fn whole_page(steps: &[Value], k: usize) -> Value {
    let Some(step) = steps.get(k) else { return Value::Null };
    let mut page = step.clone();
    let Some(n) = step["sub"][1].as_u64() else { return page };
    let from = k + 1 - step["sub"][0].as_u64().unwrap_or(1).min(k as u64 + 1) as usize;
    let over: Vec<Value> = steps[from..].iter().take(n as usize).map(|s| for_screen(s, true)).map(|s| json!({ "ref": s["ref"], "parts": s["parts"] })).collect();
    if let Some(o) = page.as_object_mut() {
        o.remove("alt");
        o.remove("sub");
        o.insert("over".into(), json!(over));
    }
    page
}

/// 장들을 본문 위에 늘어놓은 자리
struct Spots {
    /// 장마다 첫 낱말: (몇째 절, 그 절의 몇째 낱말)
    first: Vec<(usize, usize)>,
    /// 장마다 첫 조각의 낱말 수
    lead: Vec<usize>,
    /// 장마다 글자 수 (빈칸 빼고)
    chars: Vec<usize>,
    /// 절마다 낱말 수
    words: Vec<usize>,
}

impl Spots {
    fn of(pages: &[Value]) -> Spots {
        let mut s = Spots { first: vec![], lead: vec![], chars: vec![], words: vec![] };
        for page in pages {
            let (mut first, mut lead, mut chars) = (None, 0, 0);
            for p in parts(page) {
                // 나뉜 절의 둘째 조각부터는 같은 절이 이어진다
                if s.words.is_empty() || p["partIndex"].as_u64().unwrap_or(1) <= 1 {
                    s.words.push(0);
                }
                let v = s.words.len() - 1;
                let text = p["text"].as_str().unwrap_or("");
                let n = text.split_whitespace().count();
                if first.is_none() {
                    (first, lead) = (Some((v, s.words[v])), n);
                }
                s.words[v] += n;
                chars += text.chars().filter(|c| !c.is_whitespace()).count();
            }
            s.first.push(first.unwrap_or((s.words.len(), 0)));
            s.lead.push(lead);
            s.chars.push(chars);
        }
        s
    }
}

/// 두 화면의 끊는 곳이 낱말 하나 안쪽으로 붙어 있으면 같은 곳으로 본다 (낱말 하나 때문에 F6 을 한 번 더 누르지 않게).
/// 네 낱말이 안 되는 짧은 장은 그 낱말도 중요하므로 빼지 않는다
const NEAR: f32 = 1.0;

/// 예배당 장마다, 그 장이 떠 있는 동안 차례로 보일 방송 장 번호들.
/// - 첫째는 예배당 장의 첫 글자가 있는 방송 장
/// - 예배당 장의 글이 방송 장 하나보다 많으면 그 글이 놓인 방송 장을 끝까지 (다음 예배당 장에 걸친 방송 장이면 거기서 이어 보인다)
/// - 그래도 안 나오는 방송 장은 그 글이 시작하는 예배당 장에 끼운다: 방송 글은 하나도 빠지지 않는다
fn match_pages(hall: &[Value], over: &[Value]) -> Vec<Vec<usize>> {
    let (h, o) = (Spots::of(hall), Spots::of(over));
    if over.is_empty() {
        return vec![vec![]; hall.len()];
    }
    // 같은 눈금(예배당 낱말 번호)으로. 단어 바꾸기로 낱말 수가 달라진 절은 비율로 맞춘다
    let mut base = vec![0.0f32];
    for n in &h.words {
        base.push(base[base.len() - 1] + (*n).max(1) as f32);
    }
    let scale = |words: &[usize], (v, w): (usize, usize)| {
        let n = |x: &[usize]| x.get(v).copied().unwrap_or(1).max(1) as f32;
        base[v.min(base.len() - 1)] + w as f32 * n(&h.words) / n(words)
    };
    let mine: Vec<f32> = h.first.iter().map(|x| scale(&h.words, *x)).collect();
    let theirs: Vec<f32> = o.first.iter().map(|x| scale(&o.words, *x)).collect();
    let mut shows: Vec<Vec<usize>> = (0..mine.len())
        .map(|i| {
            let first = theirs.iter().rposition(|b| *b <= mine[i] + if h.lead[i] < 4 { 0.0 } else { NEAR }).unwrap_or(0);
            let end = mine.get(i + 1).copied().unwrap_or(f32::INFINITY);
            let last = theirs.iter().rposition(|b| *b < end - NEAR).unwrap_or(0).max(first);
            let room = o.chars[first..=last].iter().max().copied().unwrap_or(0);
            if h.chars[i] > room { (first..=last).collect() } else { vec![first] }
        })
        .collect();
    for (k, b) in theirs.iter().enumerate() {
        if !shows.iter().any(|x| x.contains(&k)) {
            let i = mine.iter().rposition(|a| a <= b).unwrap_or(0);
            if let Some(x) = shows.get_mut(i) {
                x.push(k);
                x.sort_unstable();
            }
        }
    }
    shows
}

/// 예배당과 똑같이 나눈 장에, 방송 규칙으로 바꾼 글을 나눠 담는다 (낱말 수가 같으면 끊는 곳도 똑같다)
fn same_split(hall: &[Value], passage: &Value, rules: &[Rule]) -> Vec<Value> {
    let text: Vec<Vec<String>> = slides::bible_parts(passage)
        .iter()
        .map(|p| replace(p["text"].as_str().unwrap_or(""), rules, Target::Bible, true).split_whitespace().map(String::from).collect())
        .collect();
    let total = Spots::of(hall).words;
    let mut seen: Vec<usize> = vec![];
    hall.iter()
        .map(|page| {
            let mut page = page.clone();
            for p in page["parts"].as_array_mut().into_iter().flatten() {
                if seen.is_empty() || p["partIndex"].as_u64().unwrap_or(1) <= 1 {
                    seen.push(0);
                }
                let v = seen.len() - 1;
                let Some(words) = text.get(v) else { continue };
                let from = seen[v];
                seen[v] += p["text"].as_str().unwrap_or("").split_whitespace().count();
                let at = |w: usize| if w >= total[v] { words.len() } else { (w * words.len() + total[v] / 2) / total[v].max(1) };
                p["text"] = json!(words[at(from).min(words.len())..at(seen[v])].join(" "));
            }
            page
        })
        .collect()
}

fn verse_key(p: &Value) -> (i64, i64) {
    (p["chapter"].as_i64().unwrap_or(0), p["verse"].as_i64().unwrap_or(0))
}

/// 걸음마다 읽기 시작하는 자리: (절, 그 절의 0~1). 되풀이한 장은 한 번만 센다
fn places(steps: &[Value]) -> Vec<Option<((i64, i64), f32)>> {
    type Seen = std::collections::HashMap<(i64, i64), f32>;
    let screen = |overlay: bool| -> Vec<Option<((i64, i64), f32)>> {
        let mut seen = Seen::new();
        let mut at: Vec<Option<((i64, i64), f32)>> = vec![];
        for (i, s) in steps.iter().enumerate() {
            let page = for_screen(s, overlay);
            if i > 0 && for_screen(&steps[i - 1], overlay)["parts"] == page["parts"] {
                at.push(at[i - 1]);
                continue;
            }
            at.push(parts(page).next().map(|p| (verse_key(p), *seen.get(&verse_key(p)).unwrap_or(&0.0))));
            for p in parts(page) {
                *seen.entry(verse_key(p)).or_default() += p["text"].as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).count() as f32;
            }
        }
        at.into_iter().map(|x| x.map(|(k, n)| (k, n / seen[&k].max(1.0)))).collect()
    };
    let (hall, over) = (screen(false), screen(true));
    steps.iter().enumerate().map(|(i, s)| if repeat(s) { over[i] } else { hall[i] }).collect()
}

/// 장을 다시 나눈 뒤: 보던 글이 있는 새 자리 (글이 없는 장이면 없음). 가사는 모두 0장 0절이라 노래 전체에서의 자리로 찾는다
pub fn same_place(old: &[Value], index: usize, new: &[Value]) -> Option<usize> {
    let (a, b) = (places(old), places(new));
    let (verse, at) = a.get(index).copied().flatten()?;
    // 나눔이 그대로면 (모양 · 낱말만 바뀐 때) 같은 번호
    if a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.map(|x| x.0) == y.map(|y| y.0)) {
        return Some(index);
    }
    let near = b.iter().rposition(|x| x.is_some_and(|(v, p)| v == verse && p <= at + 0.01));
    Some(near.unwrap_or_else(|| slides::index_of_verse(new, verse.0, verse.1)))
}

/// 큐시트에 보이는 절별 장: (절, 그 절을 읽는 장 번호들)
pub fn verse_pages(pages: &[Value]) -> Vec<(i64, Vec<usize>)> {
    let mut out: Vec<((i64, i64), Vec<usize>)> = vec![];
    for (i, s) in pages.iter().enumerate() {
        for p in parts(reading(s)) {
            let k = verse_key(p);
            match out.iter_mut().find(|x| x.0 == k) {
                Some(x) => x.1.push(i),
                None => out.push((k, vec![i])),
            }
        }
    }
    out.into_iter().map(|(k, v)| (k.1, v)).collect()
}

impl crate::core::Core {
    /// 분할 · 글꼴 · 단어 규칙이 바뀐 뒤: 다시 송출하지 않고 미리보기와 송출 묶음의 장만 새로 나눈다. 보던 글이 있는 장에 그대로 선다
    pub fn rebuild_decks(&mut self) {
        if let Some(d) = self.pres.preview.clone().and_then(|d| self.rebuilt(&d)) {
            self.pres.preview = Some(d);
        }
        if let Some(d) = self.pres.live.as_ref().map(|l| l.deck.clone()).and_then(|d| self.rebuilt(&d)) {
            if let Some(l) = &mut self.pres.live {
                l.deck = d;
            }
        }
        self.emit(crate::core::Ev::Live);
        self.emit(crate::core::Ev::Ui);
    }

    /// 묶음 하나를 새로 나눈다. 열린 큐시트의 그 자리에 같은 순서가 없으면 (다른 큐시트의 것 · 옮긴 것) 나가 있는 대로 둔다
    fn rebuilt(&mut self, deck: &crate::presentation::Deck) -> Option<crate::presentation::Deck> {
        let meta = &deck.passage;
        let ty = meta["itemType"].as_str()?;
        let item = match meta["cueId"].as_str().filter(|x| !x.is_empty()) {
            Some(id) => {
                let i = meta["cueIndex"].as_u64()? as usize;
                let it = self.cue.as_ref().filter(|q| q.id == id)?.items.get(i)?;
                let same = it["type"] == ty && it["title"] == meta["itemTitle"] && (ty != "bible" || it["ref"] == meta["query"]);
                Some((i, same.then(|| it.clone())?))
            }
            None => None,
        };
        let slides = match (ty, meta["basket"]["tile"].as_str(), item) {
            // 바구니에서 띄운 본문: 그 칸대로 (한 장만 담은 칸은 담은 그대로)
            ("bible", Some(tile), None) => self.basket_deck(tile).ok()?.slides,
            ("bible", _, item) => {
                let it = item.as_ref().map(|x| &x.1);
                let r = self.store.resolve_reference(meta["versionId"].as_str().unwrap_or(""), meta["query"].as_str().unwrap_or(""));
                if r["ok"] != true {
                    return None;
                }
                let p = crate::flow::with_parallel(self, r["passage"].clone());
                bible_slides(self.settings.get(), &p, &self.split_opts(it), it)
            }
            ("song" | "text" | "hymn" | "title", _, Some((i, _))) => self.item_deck(i).ok()?.slides,
            _ => return None,
        };
        if slides.is_empty() {
            return None;
        }
        // 그림 악보처럼 글이 없는 장은 편집 열쇠로 찾는다
        let key = deck.slides.get(deck.index).map(|s| s["ekey"].clone()).filter(|k| k.is_string());
        let index = same_place(&deck.slides, deck.index, &slides).or_else(|| slides.iter().position(|s| key.as_ref() == Some(&s["ekey"]))).unwrap_or(deck.index).min(slides.len() - 1);
        Some(crate::presentation::Deck { passage: meta.clone(), slides, index })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tpl(size: i64, side: i64) -> Value {
        crate::settings::normalize_template(&json!({ "font": { "size": size, "minSize": size.min(40) }, "padding": { "top": 80, "bottom": 80, "left": side, "right": side }, "verseNumbers": { "show": false } }))
    }

    fn passage() -> Value {
        json!({ "book": { "name": "로마서" }, "title": "로마서 8:38-39", "versionName": "개역", "verses": [
            { "book": 45, "chapter": 8, "verse": 38, "text": "내가 확신하노니 사망이나 생명이나 천사들이나 권세자들이나 현재 일이나 장래 일이나 능력이나" },
            { "book": 45, "chapter": 8, "verse": 39, "text": "높음이나 깊음이나 다른 아무 피조물이라도 우리를 우리 주 그리스도 예수 안에 있는 하나님의 사랑에서 끊을 수 없으리라" },
        ] })
    }

    fn opts() -> SplitOpts {
        SplitOpts { mode: "auto".into(), count: 1, templates: vec![tpl(100, 360), tpl(60, 160)] }
    }

    fn words(v: &[Value], overlay: bool) -> Vec<String> {
        v.iter().flat_map(|s| for_screen(s, overlay)["parts"].as_array().cloned().unwrap_or_default()).flat_map(|p| p["text"].as_str().unwrap_or("").split_whitespace().map(String::from).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn off_is_unchanged() {
        let s = json!({ "split": { "mode": "auto" } });
        assert_eq!(bible_slides(&s, &passage(), &opts(), None), slides::build_bible(&passage(), &opts()));
    }

    #[test]
    fn lines_split_at_words_and_keep_all_text() {
        let src: Vec<String> = passage()["verses"].as_array().unwrap().iter().flat_map(|v| v["text"].as_str().unwrap().split_whitespace().map(String::from).collect::<Vec<_>>()).collect();
        for n in 1..=4 {
            let s = json!({ "split": { "lines": { "main": n } } });
            let v = bible_slides(&s, &passage(), &opts(), None);
            assert_eq!(words(&v, false), src, "{n}줄: 글이 빠지거나 낱말이 잘리면 안 됨");
            let t = tpl(100, 360);
            for slide in &v {
                let parts = slide["parts"].as_array().unwrap();
                let w: Vec<Word> = parts[0]["text"].as_str().unwrap().split_whitespace().map(|x| Word { part: 0, text: x.into(), brk: false }).collect();
                assert!(wrap(&w, parts, &t).len() <= n, "{n}줄 넘음: {slide}");
                assert_eq!(parts.len(), 1, "자동 분할에서는 절마다 따로");
            }
        }
        let two = bible_slides(&json!({ "split": { "lines": { "main": 2 } } }), &passage(), &opts(), None);
        let four = bible_slides(&json!({ "split": { "lines": { "main": 4 } } }), &passage(), &opts(), None);
        assert!(two.len() > four.len());
        let counts = verse_pages(&two);
        assert_eq!(counts.iter().map(|x| x.0).collect::<Vec<_>>(), [38, 39]);
        assert_eq!(counts.into_iter().flat_map(|x| x.1).collect::<Vec<_>>(), (0..two.len()).collect::<Vec<_>>());
    }

    #[test]
    fn grouped_verses_are_cut_again() {
        let s = json!({ "split": { "lines": { "main": 2 } } });
        let mut o = opts();
        o.mode = "count".into();
        o.count = 2;
        let v = bible_slides(&s, &passage(), &o, None);
        assert!(v.len() > 1, "두 절 묶음이 두 줄을 넘으면 다시 끊는다");
        assert!(v.iter().any(|s| s["parts"].as_array().unwrap().len() == 2), "묶음 안에서는 절이 이어진다");
    }

    #[test]
    fn last_page_is_not_a_single_line() {
        assert_eq!(group_lines(5, 4, true), [0..3, 3..5]);
        assert_eq!(group_lines(5, 2, true), [0..2, 2..3, 3..5]);
        assert_eq!(group_lines(5, 4, false), [0..4, 4..5]);
        assert_eq!(group_lines(3, 1, true), [0..1, 1..2, 2..3]);
    }

    /// 넘기기 기준은 예배당: 장 수는 예배당 것, 방송은 그 장의 글이 있는 방송 장
    #[test]
    fn broadcast_follows_hall_pages() {
        let s = json!({ "split": { "lines": { "main": 1, "overlay": 4 } } });
        let hall = bible_slides(&json!({ "split": { "lines": { "main": 1 } } }), &passage(), &opts(), None);
        let v = bible_slides(&s, &passage(), &opts(), None);
        assert_eq!(v.len(), hall.len());
        for slide in &v {
            let mine = slide["parts"][0]["text"].as_str().unwrap().split_whitespace().next().unwrap();
            let theirs = for_screen(slide, true);
            assert!(theirs["parts"].as_array().unwrap().iter().any(|p| p["text"].as_str().unwrap().contains(mine)), "{mine} 가 방송 장에 없음: {theirs}");
        }
    }

    /// 낱말 범위로 만든 장들 (한 절, 낱말마다 두 글자)
    fn pages(total: usize, starts: &[usize]) -> Vec<Value> {
        let n = starts.len();
        (0..n)
            .map(|i| {
                let to = starts.get(i + 1).copied().unwrap_or(total);
                let text = (starts[i]..to).map(|k| format!("{:02}", k % 100)).collect::<Vec<_>>().join(" ");
                json!({ "kind": "bible", "ref": "시 1:1", "parts": [{ "chapter": 1, "verse": 1, "text": text, "partIndex": i + 1, "partCount": n }] })
            })
            .collect()
    }

    /// 예배당 장마다 보일 방송 장: 끊는 곳이 어긋나도 방송 글은 하나도 안 빠지고, 예배당 글이 방송에 다 나온 뒤에 예배당이 넘어간다
    #[test]
    fn which_broadcast_pages_show_on_each_hall_page() {
        let m = |hall: &[usize], over: &[usize], n: usize| match_pages(&pages(n, hall), &pages(n, over));
        assert_eq!(m(&[0, 10], &[0, 10], 20), [[0], [1]], "똑같이 끊기면 한 장씩");
        assert_eq!(m(&[0], &[0, 6, 12], 18), [[0, 1, 2]], "예배당 한 장 = 방송 세 장");
        assert_eq!(m(&[0, 10, 20], &[0], 30), [[0], [0], [0]], "방송이 덜 끊기면 예배당 장만 넘어간다");
        assert_eq!(m(&[0, 72], &[0, 48, 96], 120), [[0, 1], [1, 2]], "걸친 방송 장은 다음 예배당 장에서 이어 보인다");
        assert_eq!(m(&[0, 10, 20, 30, 40], &[0, 42], 50), [vec![0], vec![0], vec![0], vec![0], vec![0, 1]], "끝에 남은 방송 장도 나온다");
        assert_eq!(m(&[0, 20], &[0, 19], 40), [[0], [1]], "낱말 하나 차이는 같은 곳");
        assert_eq!(m(&[0, 20], &[0, 21], 40), [[0], [1]], "낱말 하나 차이는 같은 곳");
        assert_eq!(m(&[0], &[0, 1, 2], 20), [[0, 1, 2]], "낱말 하나짜리 장도 빠지지 않는다");
        assert_eq!(m(&[0, 10, 11], &[0, 11], 20), [[0], [0], [1]], "낱말 하나짜리 예배당 장이 떠 있을 때 방송이 앞서가지 않는다");
        // 어떻게 끊겨도: 방송 장이 차례대로 모두 나오고 되돌아가지 않는다
        for (a, b) in [(7, 5), (5, 7), (3, 8), (8, 3), (4, 6), (6, 4), (9, 2)] {
            let (h, o): (Vec<usize>, Vec<usize>) = ((0..61).step_by(a).collect(), (0..61).step_by(b).collect());
            let shows = m(&h, &o, 61);
            let mut flat = shows.concat();
            assert!(flat.windows(2).all(|w| w[0] <= w[1]), "{a}:{b} 되돌아감 {shows:?}");
            flat.dedup();
            assert_eq!(flat, (0..o.len()).collect::<Vec<_>>(), "{a}:{b} 빠진 방송 장 {shows:?}");
        }
    }

    /// 방송이 예배당보다 잘게 끊기면 방송 장이 모두 차례로 나오고, 그동안 예배당 장은 그대로다
    #[test]
    fn finer_broadcast_is_stepped_before_next_hall_page() {
        let o = SplitOpts { mode: "auto".into(), count: 1, templates: vec![tpl(60, 160), tpl(100, 360)] };
        let src: Vec<String> = passage()["verses"].as_array().unwrap().iter().flat_map(|v| v["text"].as_str().unwrap().split_whitespace().map(String::from).collect::<Vec<_>>()).collect();
        for main in [0, 4] {
            let v = bible_slides(&json!({ "split": { "lines": { "main": main, "overlay": 1 } } }), &passage(), &o, None);
            let over = paged(&passage(), &o, &o.templates[1], 1, true, &[], true);
            let mut seen: Vec<Value> = v.iter().map(|s| payload(s, true)["parts"].clone()).collect();
            seen.dedup();
            assert_eq!(seen, over.iter().map(|s| s["parts"].clone()).collect::<Vec<_>>(), "방송 장이 차례대로 모두 나와야 함");
            let hall: Vec<Value> = v.iter().filter(|s| !repeat(s)).map(|s| payload(s, false)).collect();
            assert!(v.len() > hall.len());
            assert_eq!(words(&hall, false), src, "예배당 글도 그대로");
            for (i, s) in v.iter().enumerate().filter(|x| repeat(x.1)) {
                assert_eq!(payload(s, false), payload(&v[i - 1], false), "방송 장만 넘어가는 걸음에서 예배당은 그대로");
                assert_ne!(payload(s, true), payload(&v[i - 1], true));
            }
            // 절을 고르면 그 절을 읽는 방송 장으로
            let k = slides::index_of_verse(&v, 8, 39);
            assert!(words(&v[k..=k], true)[0].starts_with("높음이나"), "{:?}", v[k]);
            assert_eq!(verse_pages(&v)[1].1[0], k);
        }
    }

    /// 로마서 두 절이 든 시험본. 예배당은 끊지 않고 방송은 한 줄씩
    fn core(lines: Value) -> crate::core::Core {
        let dir = std::env::temp_dir().join("wp-test-data").join(crate::util::short_id("reflow"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bible.db"), b"").unwrap();
        let mut c = crate::core::Core::open(dir.clone(), dir, None).unwrap();
        let row = |v: &Value| crate::importer::Row { book: 45, chapter: 8, verse: v["verse"].as_i64().unwrap(), text: v["text"].as_str().unwrap().into() };
        let data = crate::importer::Data { verses: passage()["verses"].as_array().unwrap().iter().map(row).collect(), ..Default::default() };
        crate::importer::replace_version(&c.store.db, &json!({ "id": "t", "name": "시험본" }), &data).unwrap();
        c.store.reload_structure().unwrap();
        c.set_version("t");
        c.settings.update(|d| d["split"]["lines"] = lines);
        c
    }
    fn with_items(c: &mut crate::core::Core, items: Vec<Value>) {
        c.cue = Some(crate::db::Cue { id: "A".into(), name: "A".into(), service_date: String::new(), start_time: String::new(), items, memo: String::new(), pinned: false, template: false });
    }
    fn index(c: &crate::core::Core) -> usize {
        c.pres.live.as_ref().unwrap().deck.index
    }
    /// 지금 (예배당, 방송) 화면에 나가는 글
    fn on_air(c: &crate::core::Core) -> (Value, Value) {
        let g = |o: &str| {
            let s = c.output_payload(o)["slide"].clone();
            assert!(s.get("alt").is_none() && s.get("sub").is_none(), "넘기기용 칸은 출력에 보내지 않는다");
            s
        };
        (g("main"), g("overlay"))
    }

    /// F6 = 방송 장부터 하나씩, 다 넘기면 다음 예배당 장. F5 는 그대로 거꾸로. 리모컨 · 외부 신호도 같다
    #[test]
    fn f6_f5_and_remote_step_broadcast_pages_first() {
        let mut c = core(json!({ "main": 0, "overlay": 1 }));
        with_items(&mut c, vec![json!({ "type": "bible", "title": "봉독", "ref": "롬 8:38-39" }), json!({ "type": "bible", "title": "말씀", "ref": "롬 8:39" })]);
        crate::trigger::send_cue_item(&mut c, 0).unwrap();
        let steps = c.pres.live.as_ref().unwrap().deck.slides.clone();
        let n = steps.len();
        assert!(steps.iter().filter(|s| repeat(s)).count() >= 2 && n > 3, "{n}");
        let mut down = vec![on_air(&c)];
        for i in 1..n {
            c.step(1);
            assert_eq!(index(&c), i);
            down.push(on_air(&c));
            assert_eq!(down[i].0 == down[i - 1].0, repeat(&steps[i]), "예배당은 방송 장이 끝나야 넘어간다");
        }
        // 방송에 두 절의 글이 하나도 빠지지 않고 나왔다
        let mut over: Vec<Value> = down.iter().map(|x| x.1.clone()).collect();
        over.dedup();
        let src: Vec<String> = passage()["verses"].as_array().unwrap().iter().flat_map(|v| v["text"].as_str().unwrap().split_whitespace().map(String::from).collect::<Vec<_>>()).collect();
        assert_eq!(words(&over, false), src);
        // 끝에서 F6 = 다음 순서, 거기서 F5 = 앞 순서의 마지막 걸음
        c.step(1);
        assert_eq!((c.pres.live.as_ref().unwrap().deck.passage["cueIndex"].clone(), index(&c)), (json!(1), 0));
        c.step(-1);
        assert_eq!(on_air(&c), down[n - 1]);
        for i in (0..n - 1).rev() {
            c.step(-1);
            assert_eq!(on_air(&c), down[i], "F5 는 F6 을 거꾸로");
        }
        // 휴대폰 리모컨 · 스트림덱: 같은 차례
        for i in 1..n {
            if i % 2 == 0 { crate::remote::act(&mut c, &json!({ "action": "next" })).unwrap(); } else { crate::trigger::run(&mut c, "next", &Default::default()).unwrap(); }
            assert_eq!(on_air(&c), down[i]);
        }
        crate::remote::act(&mut c, &json!({ "action": "prev" })).unwrap();
        assert_eq!(on_air(&c), down[n - 2]);
        // 리모컨 글: 지금 읽는 방송 장과, 다음을 누르면 나올 방송 장
        let r = crate::remote::state_for(&c)["live"].clone();
        let say = |i: usize| format!("{} · {}", sub_label(&steps[i]).unwrap(), crate::remote::slide_text(for_screen(&steps[i], true)));
        assert_eq!((r["text"].as_str().unwrap(), r["next"].as_str().unwrap()), (say(n - 2).as_str(), say(n - 1).as_str()));
        // 무대 화면의 '다음' 은 다음 예배당 장
        c.goto_live(0);
        let next = (1..n).find(|i| !repeat(&steps[*i])).map(|i| payload(&steps[i], false)).unwrap_or(Value::Null);
        assert_eq!(c.stage_payload()["nextSlide"], next);
        // 'OBS 전체' 면 방송도 예배당 장: 바뀌는 것 없는 걸음을 건너뛴다
        c.obs_full = true;
        c.step(1);
        let hall = (1..n).filter(|i| !repeat(&steps[*i])).collect::<Vec<_>>();
        if let Some(i) = hall.first() {
            assert_eq!(index(&c), *i);
            c.step(-1);
            assert_eq!(index(&c), 0);
        } else {
            assert_eq!(c.pres.live.as_ref().unwrap().deck.passage["cueIndex"], 1, "예배당 장이 하나뿐이면 바로 다음 순서");
        }
    }

    /// 방송이 덜 끊긴 때: 예배당 장만 넘어가고 방송은 그 글이 있는 장
    #[test]
    fn coarser_broadcast_follows_hall_steps() {
        let mut c = core(json!({ "main": 1, "overlay": 4 }));
        c.preview_passage(&passage(), "롬8:38-39", None);
        c.send_preview();
        let steps = c.pres.live.as_ref().unwrap().deck.slides.clone();
        assert!(steps.len() > 2 && !steps.iter().any(repeat));
        for s in &steps[1..] {
            c.step(1);
            assert_eq!(on_air(&c), (payload(s, false), payload(s, true)));
        }
        c.step(-1);
        assert_eq!(index(&c), steps.len() - 2);
    }

    /// 꾸미기 · 건너뛰기는 예배당 장에 하고 방송 장에도 들어간다. PPT 는 예배당 장마다 한 장, 바구니는 그 예배당 장 통째
    #[test]
    fn edits_export_and_basket_use_hall_pages() {
        let mut c = core(json!({ "main": 0, "overlay": 1 }));
        c.settings.update(|d| (d["split"]["mode"], d["split"]["count"]) = (json!("count"), json!(1)));
        let it = json!({ "type": "bible", "title": "봉독", "ref": "롬 8:38-39", "edits": { "1": { "bg": "#112233", "main": { "bold": true } } } });
        with_items(&mut c, vec![it.clone()]);
        let d = c.item_deck(0).unwrap();
        let hall: Vec<&Value> = d.slides.iter().filter(|s| !repeat(s)).collect();
        assert!(hall.len() >= 2 && d.slides.len() > hall.len());
        for s in &d.slides {
            let on = s["ekey"] == "1";
            assert_eq!((s["bg"] == "#112233", for_screen(s, true)["bg"] == "#112233"), (on, on), "{s}");
            assert_eq!((s["edit"].is_object(), for_screen(s, true)["edit"].is_object()), (on, on));
        }
        assert_eq!(c.cue_pptx_plan().unwrap().slides.len(), hall.len());
        // 방송 둘째 장에서 담아도 그 예배당 장의 방송 장이 모두 들어 있다
        let k = d.slides.iter().position(repeat).unwrap();
        let tile = c.basket_tile_of_slide(&d, k).unwrap();
        let mine: Vec<Value> = c.basket_deck_of(&tile).unwrap().slides.iter().map(|s| for_screen(s, true)["parts"].clone()).collect();
        assert_eq!(mine, d.slides.iter().filter(|s| s["ekey"] == d.slides[k]["ekey"]).map(|s| for_screen(s, true)["parts"].clone()).collect::<Vec<_>>());
        // 첫 예배당 장을 건너뛰면 그 방송 장들도 빠진다
        let mut skip = it;
        skip["skip"] = json!([0]);
        with_items(&mut c, vec![skip]);
        let left = c.item_deck(0).unwrap().slides;
        assert_eq!(left.len(), d.slides.iter().filter(|s| s["base"] != 0).count());
    }

    /// 줄 수 · 글자 크기를 바꾸면 보던 글이 있는 장에 그대로 (되풀이하는 후렴에서도 첫 장으로 돌아가지 않는다)
    #[test]
    fn resplit_keeps_the_place() {
        let mut c = core(json!({ "main": 1, "overlay": 0 }));
        let lyr = "[V1]\n첫 절 가사\n둘째 줄\n\n[C]\n후렴 가사\n\n[V2]\n둘째 절";
        with_items(&mut c, vec![json!({ "type": "bible", "title": "봉독", "ref": "롬 8:38-39" }), json!({ "type": "song", "title": "찬양", "lyrics": lyr.replace("[C]", "[후렴]"), "order": "" })]);
        crate::trigger::send_cue_item(&mut c, 0).unwrap();
        let n = c.pres.live.as_ref().unwrap().deck.slides.len();
        c.goto_live(n - 1);
        c.settings.update(|d| d["split"]["lines"] = json!({ "main": 0, "overlay": 1 }));
        c.rebuild_decks();
        let l = c.pres.live.as_ref().unwrap().deck.clone();
        assert!(words(&[reading(&l.slides[l.index]).clone()], false).iter().any(|w| w == "없으리라"), "마지막 글을 보던 자리: {}", l.slides[l.index]);
        let first = words(&[reading(&l.slides[l.index]).clone()], false)[0].clone();
        c.settings.update(|d| d["split"]["lines"] = json!({ "main": 1, "overlay": 0 }));
        c.rebuild_decks();
        let l = c.pres.live.as_ref().unwrap().deck.clone();
        assert!(words(&l.slides[l.index..=l.index], false).contains(&first), "{first}: {}", l.slides[l.index]);
        // 노래: 셋째 장을 보던 중 디자인을 바꿔도 셋째 장
        crate::trigger::send_cue_item(&mut c, 1).unwrap();
        c.goto_live(2);
        let id = c.template_for("main")["id"].clone();
        c.settings.update(|d| d["templates"].as_array_mut().unwrap().iter_mut().find(|t| t["id"] == id).unwrap()["font"]["size"] = json!(90));
        c.rebuild_decks();
        let l = c.pres.live.as_ref().unwrap().deck.clone();
        assert_eq!(words(&l.slides[l.index..=l.index], false), ["둘째", "절"]);
        // 열린 큐시트의 그 자리가 다른 순서로 바뀌었으면 나가 있는 것을 그대로 둔다
        c.cue.as_mut().unwrap().items.swap(0, 1);
        c.settings.update(|d| d["split"]["lines"] = json!({ "main": 2, "overlay": 0 }));
        c.rebuild_decks();
        assert_eq!(c.pres.live.as_ref().unwrap().deck.slides, l.slides);
    }

    #[test]
    fn word_rules() {
        let mut a = Rule::new();
        (a.from, a.to) = ("확신하노니".into(), "믿노니".into());
        let mut b = Rule::new();
        (b.from, b.to, b.screen) = ("사망".into(), "죽음".into(), "overlay".into());
        let mut c = Rule::new();
        (c.from, c.to, c.bible, c.notice) = ("목사".into(), "사관".into(), false, true);
        let mut s = json!({});
        store(&mut s, true, &[a.clone(), b, c, Rule::new()]);
        assert_eq!(stored(&s).1.len(), 3, "빈 규칙은 저장하지 않음");
        let p = passage();
        let v = bible_slides(&s, &p, &opts(), None);
        assert!(v[0]["parts"][0]["text"].as_str().unwrap().starts_with("내가 믿노니 사망"));
        assert!(for_screen(&v[0], true)["parts"][0]["text"].as_str().unwrap().contains("죽음"));
        assert!(p["verses"][0]["text"].as_str().unwrap().contains("확신하노니"), "원문은 그대로");
        let mut text = vec![json!({ "kind": "text", "ref": "광고", "parts": [{ "text": "목사 확신하노니" }] })];
        text_slides(&s, "text", &mut text);
        assert_eq!(text[0]["parts"][0]["text"], "사관 확신하노니");
        assert!(text[0].get("alt").is_none());
        assert_eq!(import(&export(&[a.clone()])).unwrap(), [a.clone()]);
        assert!(import("{}").is_err() && import("가").is_err());
        // 끄면 그대로
        store(&mut s, false, &[a.clone()]);
        assert_eq!(bible_slides(&s, &p, &opts(), None), slides::build_bible(&p, &opts()));
        let m = preview_marks("내가 확신하노니 끝", &[a], Target::Bible, false);
        assert_eq!(m, [("내가 ".to_string(), false), ("믿노니".to_string(), true), (" 끝".to_string(), false)]);
    }
}
