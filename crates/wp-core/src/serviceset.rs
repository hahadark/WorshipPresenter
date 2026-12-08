//! 비상용 예배 세트(.wpset, zip): 지금 연 큐시트와 거기 쓰인 것만 파일 하나로 묶어 USB 로 옮긴다.
//! '다른 컴퓨터로 옮기기'(movedata)를 넓힌 것 — 그쪽은 자료 전체를 그 PC 에 **바꿔 끼우고**,
//! 이쪽은 세트만의 자료 폴더를 따로 풀어 **그 PC 의 자료는 건드리지 않는다**.
//!
//! 안 모양 = 작은 자료 폴더: manifest.json · bible.db(이 큐시트 · 쓰인 번역본 · 곡) · settings.json(템플릿 · 테마 · 구성) ·
//! files/(밖에 있던 그림 · 영상 · 음악 · PPT) · media/ · hymn-cache/ · hymnal/ .
//! 파일 위치는 PC 마다 다르므로 `wpset:path:` · `wpset:lib:` · `wpset:furl:` 표시로 적고, 풀 때 그 PC 의 폴더로 바꾼다.

use crate::core::Core;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const EXT: &str = "wpset";
const FORMAT: &str = "worshippresenter-set";
const MARK_PATH: &str = "wpset:path:";
const MARK_LIB: &str = "wpset:lib:";
const MARK_FURL: &str = "wpset:furl:";

/// 설정에서 세트로 가져가지 않는 것: 비밀 글 · 연결 · 그 PC 의 폴더
const DROP_KEYS: &[&str] = &[
    "ai", "remote", "lanOutput", "obs", "webAccount", "cueLink", "phoneCam", "webedit", "triggerKey", "devices", "companion",
    "syncDir", "imageFolders", "audioFolders", "videoFolders", "hymnFolders", "droppedFiles", "history", "bethlehemDir",
    "songInboxDir", "songDownloadDir", "home", "preService", "schedule",
];
/// 풀 때 그 PC 의 것을 따르는 설정 (화면 연결 · 조작 습관)
const LOCAL_KEYS: &[&str] = &["port", "output", "obs", "remote", "lanOutput", "uiLang", "ui", "shortcuts", "rsProLayout", "globalShortcuts"];

/// 묶을 것 (코어를 잠근 채 모으고, 파일 쓰기는 잠금 밖에서)
pub struct Plan {
    data_dir: PathBuf,
    cue_id: String,
    name: String,
    items: Vec<Value>,
    basket: Option<Value>,
    settings: Value,
    versions: BTreeSet<String>,
    songs: BTreeSet<String>,
    /// 세트 안 이름 → 원본 파일
    files: BTreeMap<String, PathBuf>,
    /// 세트 안 이름 → 내용
    blobs: BTreeMap<String, Vec<u8>>,
    /// 알려 줄 것 (인터넷이 필요함 · 파일 없음 …)
    pub warnings: Vec<String>,
}

struct Collect<'a> {
    core: &'a Core,
    files: BTreeMap<String, PathBuf>,
    blobs: BTreeMap<String, Vec<u8>>,
    /// 원본 → 세트 안 이름
    seen: HashMap<PathBuf, String>,
    scores: BTreeSet<(String, i64)>,
    missing: BTreeSet<String>,
}

impl Collect<'_> {
    /// 밖에 있는 파일 하나 → files/<번호>/<원래 이름>
    fn outside(&mut self, p: &Path) -> String {
        if let Some(n) = self.seen.get(p) {
            return n.clone();
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        let rel = format!("files/{}/{name}", self.seen.len() + 1);
        self.seen.insert(p.to_path_buf(), rel.clone());
        self.files.insert(rel.clone(), p.to_path_buf());
        rel
    }

    /// 자료 폴더의 media/ 파일 (이름 그대로)
    fn media(&mut self, name: &str) {
        let p = self.core.media_dir.join(name);
        if name.contains("..") || name.contains(['/', '\\']) {
            return;
        }
        if p.is_file() {
            self.files.insert(format!("media/{name}"), p);
        } else {
            self.missing.insert(name.to_string());
        }
    }

    /// 찬송가 그림 캐시 폴더 통째
    fn hymn_cache(&mut self, key: &str) {
        let Some(meta) = crate::hymns::cache_path(self.core, key, "meta.json") else { return };
        let Some(dir) = meta.parent() else { return };
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_file() {
                self.files.insert(format!("hymn-cache/{key}/{}", e.file_name().to_string_lossy()), e.path());
            }
        }
    }

    /// 글 하나 → 파일이면 담고, 바꿔 적을 글이 있으면 돌려준다
    fn text(&mut self, s: &str) -> Option<String> {
        if let Some(name) = s.strip_prefix("/media/") {
            self.media(&crate::lan::pct_decode(name.split(['?', '#']).next().unwrap_or(name)));
            return None;
        }
        if let Some(rest) = s.strip_prefix("/hymn/") {
            if let Some((key, _)) = rest.split_once('/') {
                self.hymn_cache(key);
            }
            return None;
        }
        if let Some(rest) = s.strip_prefix("/hymnal/score/") {
            if let Some((book, file)) = rest.split_once('/') {
                if let Some(n) = file.strip_suffix(".png").and_then(|n| n.parse().ok()) {
                    self.scores.insert((crate::lan::pct_decode(book), n));
                }
            }
            return None;
        }
        if let Some(enc) = s.strip_prefix("/lib/file?p=") {
            let p = PathBuf::from(crate::lan::pct_decode(enc.split('&').next().unwrap_or(enc)));
            if p.is_file() {
                return Some(format!("{MARK_LIB}{}", self.outside(&p)));
            }
            self.missing.insert(p.display().to_string());
            return None;
        }
        if let Some(rest) = s.strip_prefix("file:///") {
            let d = crate::lan::pct_decode(&rest.replace('+', "%2B"));
            let p = if cfg!(windows) { PathBuf::from(&d) } else { PathBuf::from(format!("/{d}")) };
            if p.is_file() {
                return Some(format!("{MARK_FURL}{}", self.outside(&p)));
            }
            self.missing.insert(p.display().to_string());
            return None;
        }
        // 그림 주소가 글 가운데에 든 것 (CSS url(/media/…))
        if s.contains("/media/") && !s.starts_with("http") {
            for part in s.split("/media/").skip(1) {
                let name: String = part.chars().take_while(|c| !"\"') \n?#".contains(*c)).collect();
                if !name.is_empty() && self.core.media_dir.join(&name).is_file() {
                    self.media(&name);
                }
            }
            return None;
        }
        let b = s.as_bytes();
        let looks_path = s.len() < 1000 && !s.contains('\n') && ((b.len() > 2 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || s.starts_with("\\\\") || (!cfg!(windows) && s.starts_with('/')));
        if looks_path {
            let p = PathBuf::from(s);
            if p.is_file() {
                return Some(format!("{MARK_PATH}{}", self.outside(&p)));
            }
            if p.extension().is_some() {
                self.missing.insert(s.to_string());
            }
        }
        None
    }

    fn walk(&mut self, v: &mut Value) {
        match v {
            Value::String(s) => {
                if let Some(n) = self.text(s) {
                    *s = n;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.walk(x)),
            Value::Object(o) => o.values_mut().for_each(|x| self.walk(x)),
            _ => {}
        }
    }
}

fn any_str(v: &Value, f: &impl Fn(&str) -> bool) -> bool {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().any(|x| any_str(x, f)),
        Value::Object(o) => o.values().any(|x| any_str(x, f)),
        _ => false,
    }
}

/// 지금 연 큐시트로 묶을 것을 모은다. 찬송가 PPT 그림이 아직 없으면 오류(만들기를 시작해 둔다)
pub fn plan(core: &Core) -> Result<Plan> {
    use crate::i18n::{tr, tr_args};
    let Some(cue) = core.cue.clone() else { bail!(tr("열린 큐시트가 없습니다.")) };
    if cue.items.is_empty() {
        bail!(tr("큐시트에 순서가 없습니다."));
    }
    let mut c = Collect { core, files: BTreeMap::new(), blobs: BTreeMap::new(), seen: HashMap::new(), scores: BTreeSet::new(), missing: BTreeSet::new() };
    let mut warnings = vec![];
    let mut items = cue.items.clone();
    let mut versions = BTreeSet::new();
    let mut songs = BTreeSet::new();
    for k in ["versionId", "parallelVersionId"] {
        versions.insert(core.settings.str(&[k]));
    }
    let mut hymn_books = false;
    for (i, it) in items.iter_mut().enumerate() {
        let title = it["title"].as_str().unwrap_or("").to_string();
        let label = format!("{}. {title}", i + 1);
        let ty = it["type"].as_str().unwrap_or("").to_string();
        if let Some(v) = it["versionId"].as_str().filter(|v| !v.is_empty()) {
            versions.insert(v.to_string());
        }
        if let Some(s) = it["songId"].as_str().filter(|v| !v.is_empty()) {
            songs.insert(s.to_string());
        }
        if ty == "video" && it["file"].as_str().is_some_and(|f| crate::youtube::parse(f).is_some()) {
            warnings.push(tr_args("{1} — 유튜브 영상은 인터넷이 있어야 나옵니다.", &[&label]));
        } else if any_str(it, &|s| s.starts_with("http://") || s.starts_with("https://")) && ty != "song" && ty != "text" {
            warnings.push(tr_args("{1} — 인터넷 주소를 쓰는 순서입니다. 인터넷이 있어야 나옵니다.", &[&label]));
        }
        if ty == "camera" {
            warnings.push(tr_args("{1} — 카메라 순서는 그 PC 에 연결된 카메라를 다시 골라야 합니다.", &[&label]));
        }
        // 찬송가 PPT: 만들어 둔 그림까지 함께 (옮긴 PC 에 PowerPoint 가 없어도 나오게)
        if ty == "hymn" {
            let file = it["file"].as_str().unwrap_or("").to_string();
            if !file.is_empty() {
                hymn_books = true;
                match crate::hymns::load(core, &file) {
                    Ok(meta) => {
                        let rel = c.outside(Path::new(&file));
                        let mut m = meta.clone();
                        c.walk(&mut m); // slides · scores · layerBgs 의 /hymn/ 주소
                        let layer_key = crate::hymns::read_layers_k(core, &meta).map(|x| x.0);
                        for key in meta["key"].as_str().map(String::from).into_iter().chain(layer_key) {
                            c.hymn_cache(&key);
                            // meta.json 의 file 은 옮긴 PC 의 위치로 (그 값으로 캐시를 찾는다)
                            let name = format!("hymn-cache/{key}/meta.json");
                            if let Some(src) = c.files.remove(&name) {
                                let text = std::fs::read_to_string(&src).unwrap_or_default();
                                if let Ok(mut mj) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
                                    if mj["file"].is_string() {
                                        mj["file"] = json!(format!("{MARK_PATH}{rel}"));
                                    }
                                    c.blobs.insert(name, mj.to_string().into_bytes());
                                }
                            }
                        }
                    }
                    Err(e) if e == crate::hymns::BUILDING => bail!(tr_args("{1} — 찬송가 그림을 만드는 중입니다. 끝난 뒤 다시 저장하세요.", &[&label])),
                    Err(e) => warnings.push(format!("{label} — {e}")),
                }
            }
        }
        c.walk(it);
    }
    // 바구니('이번 예배') · 설정(템플릿 · 테마 · 화면 구성 · 오버레이의 그림)
    let mut basket = core.store.db.query_row("SELECT items FROM CueBaskets WHERE cue_id = ?", [&cue.id], |r| r.get::<_, String>(0)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(b) = basket.as_mut() {
        c.walk(b);
    }
    let mut settings = core.settings.get().clone();
    if let Some(o) = settings.as_object_mut() {
        for k in DROP_KEYS {
            o.remove(*k);
        }
    }
    c.walk(&mut settings);
    if settings["sources"].as_array().is_some_and(|a| !a.is_empty()) {
        warnings.push(tr("웹 페이지 소스를 쓰는 화면 구성은 인터넷이 있어야 나옵니다."));
    }
    // 악보 그림: 쓰는 장만 작은 .cmp 로
    let mut books: BTreeMap<String, Vec<(i64, Vec<u8>)>> = BTreeMap::new();
    for (book, n) in c.scores.clone() {
        match crate::hymnal::score(core, &book, n) {
            Some(png) => books.entry(book).or_default().push((n, png)),
            None => warnings.push(tr_args("{1} {2}장 악보를 찾지 못했습니다.", &[&book, &n])),
        }
    }
    for (book, pages) in books {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, png) in pages {
            z.start_file(format!("p{n}.png"), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
            z.write_all(&png)?;
        }
        c.blobs.insert(format!("hymnal/{book}.cmp"), z.finish()?.into_inner());
    }
    // 찬송가 PPT 의 OBS 자막이 가사 파일에서 오는 경우
    if hymn_books {
        if let Some(f) = crate::hymnal::find(core, "새찬송가", ".hdb") {
            c.files.insert("hymnal/새찬송가.hdb".into(), f);
        }
    }
    for m in &c.missing {
        warnings.push(tr_args("파일이 없어 담지 못했습니다: {1}", &[m]));
    }
    versions.remove("");
    Ok(Plan { data_dir: core.data_dir.clone(), cue_id: cue.id, name: cue.name, items, basket, settings, versions, songs, files: c.files, blobs: c.blobs, warnings })
}

/// 이 큐시트 · 쓰인 번역본 · 곡만 남긴 DB 사본
fn small_db(p: &Plan, tmp: &Path) -> Result<()> {
    {
        let c = rusqlite::Connection::open_with_flags(p.data_dir.join("bible.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute("VACUUM INTO ?", [tmp.to_string_lossy().to_string()])?;
    }
    let c = rusqlite::Connection::open(tmp)?;
    let has = |t: &str| c.query_row("SELECT 1 FROM sqlite_master WHERE name = ?", [t], |_| Ok(())).is_ok();
    let list = |s: &BTreeSet<String>| if s.is_empty() { "''".to_string() } else { s.iter().map(|x| format!("'{}'", x.replace('\'', "''"))).collect::<Vec<_>>().join(",") };
    c.execute("DELETE FROM Cuesheets WHERE id != ?", [&p.cue_id])?;
    c.execute("UPDATE Cuesheets SET items = ?, deleted_at = '' WHERE id = ?", [serde_json::to_string(&p.items)?, p.cue_id.clone()])?;
    if has("CueBaskets") {
        c.execute("DELETE FROM CueBaskets", [])?;
        if let Some(b) = &p.basket {
            c.execute("INSERT INTO CueBaskets (cue_id, items) VALUES (?, ?)", [p.cue_id.clone(), b.to_string()])?;
        }
    }
    if has("Songs") {
        c.execute(&format!("DELETE FROM Songs WHERE id NOT IN ({})", list(&p.songs)), [])?;
    }
    for (t, col) in [("BibleVerses", "version_id"), ("BibleHeadings", "version_id"), ("BibleNotes", "version_id"), ("BibleVersions", "id")] {
        if has(t) {
            c.execute(&format!("DELETE FROM {t} WHERE {col} NOT IN ({})", list(&p.versions)), [])?;
        }
    }
    for t in ["Commentaries", "CommentaryEntries", "UsageLog"] {
        if has(t) {
            c.execute(&format!("DELETE FROM {t}"), [])?;
        }
    }
    if has("BibleVersesFts") {
        c.execute("INSERT INTO BibleVersesFts(BibleVersesFts) VALUES('rebuild')", [])?;
    }
    c.execute_batch("VACUUM")?;
    Ok(())
}

/// 세트 파일 쓰기. { size, files, warnings }
pub fn write(p: &Plan, out: &Path) -> Result<Value> {
    let tmp_db = std::env::temp_dir().join(format!("wpset-{}-{}.db", std::process::id(), crate::util::now_ms()));
    let part = out.with_extension(format!("{EXT}.part"));
    let result = (|| -> Result<Value> {
        small_db(p, &tmp_db)?;
        {
            let f = std::fs::File::create(&part).with_context(|| crate::i18n::tr_args("파일을 만들지 못했습니다: {1}", &[&part.display()]))?;
            let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
            let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
            z.start_file("manifest.json", opt)?;
            z.write_all(serde_json::to_string_pretty(&json!({ "format": FORMAT, "version": 1, "name": p.name, "cueId": p.cue_id, "createdAt": crate::util::iso_now(), "host": crate::sync::hostname(), "app": env!("CARGO_PKG_VERSION"), "warnings": p.warnings }))?.as_bytes())?;
            z.start_file("bible.db", opt)?;
            std::io::copy(&mut std::fs::File::open(&tmp_db)?, &mut z)?;
            z.start_file("settings.json", opt)?;
            z.write_all(serde_json::to_string_pretty(&p.settings)?.as_bytes())?;
            for (name, bytes) in &p.blobs {
                z.start_file(name.as_str(), opt)?;
                z.write_all(bytes)?;
            }
            for (name, src) in &p.files {
                let packed = matches!(src.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "mp4" | "webm" | "mov" | "mp3" | "m4a" | "zip" | "pptx" | "cmp"));
                z.start_file(name.as_str(), if packed { stored } else { opt })?;
                std::io::copy(&mut std::fs::File::open(src).with_context(|| crate::i18n::tr_args("파일을 읽지 못했습니다: {1}", &[&src.display()]))?, &mut z)?;
            }
            z.finish()?.flush()?;
        }
        let _ = std::fs::remove_file(out);
        std::fs::rename(&part, out)?;
        Ok(json!({ "size": std::fs::metadata(out).map(|m| m.len()).unwrap_or(0), "files": p.files.len(), "warnings": p.warnings }))
    })();
    let _ = std::fs::remove_file(&tmp_db);
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut p = PathBuf::new();
    for c in name.split(['/', '\\']) {
        if c.is_empty() || c == "." || c == ".." || c.contains(':') {
            return None;
        }
        p.push(c);
    }
    (!p.as_os_str().is_empty()).then_some(p)
}

/// 표시(wpset:…) → 풀어 놓은 폴더의 위치
fn expand(v: &mut Value, dir: &Path) {
    let at = |rel: &str| safe_rel(rel).map(|r| dir.join(r));
    match v {
        Value::String(s) => {
            let new = if let Some(r) = s.strip_prefix(MARK_PATH) {
                at(r).map(|p| p.to_string_lossy().to_string())
            } else if let Some(r) = s.strip_prefix(MARK_LIB) {
                at(r).map(|p| crate::library::file_url(&p))
            } else if let Some(r) = s.strip_prefix(MARK_FURL) {
                at(r).map(|p| format!("file:///{}", p.to_string_lossy().replace('\\', "/").trim_start_matches('/')))
            } else {
                None
            };
            if let Some(n) = new {
                *s = n;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| expand(x, dir)),
        Value::Object(o) => o.values_mut().for_each(|x| expand(x, dir)),
        _ => {}
    }
}

/// 세트 → `base`/sets/<이름> 자료 폴더. `local` = 이 PC 의 지금 설정(화면 연결 등을 따라감).
/// 이 PC 의 자료는 건드리지 않는다. { dir, name, warnings }
pub fn open_set(base: &Path, file: &Path, local: &Value) -> Result<Value> {
    use crate::i18n::tr;
    let bad = || anyhow::anyhow!(tr("워십프리젠터 예배 세트 파일이 아닙니다."));
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(file)?)).map_err(|_| bad())?;
    let manifest: Value = {
        let mut s = String::new();
        z.by_name("manifest.json").map_err(|_| bad())?.take(1 << 20).read_to_string(&mut s)?;
        serde_json::from_str(&s).unwrap_or(Value::Null)
    };
    if manifest["format"] != FORMAT {
        return Err(bad());
    }
    let stem: String = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || " -_()".contains(*c)).take(60).collect();
    let stem = if stem.trim().is_empty() { "set".to_string() } else { stem.trim().to_string() };
    // 세트를 연 창에서 또 열어도 sets 안에 sets 를 만들지 않는다
    let root = match base.parent() {
        Some(p) if p.file_name().is_some_and(|n| n == "sets") => p.to_path_buf(),
        _ => base.join("sets"),
    };
    std::fs::create_dir_all(&root)?;
    let mut dir = root.join(&stem);
    let mut n = 2;
    while dir.exists() {
        dir = root.join(format!("{stem}-{n}"));
        n += 1;
    }
    let tmp = root.join(format!(".open-{}-{}", std::process::id(), crate::util::now_ms()));
    std::fs::create_dir_all(&tmp)?;
    let r = (|| -> Result<()> {
        for i in 0..z.len() {
            let mut e = z.by_index(i)?;
            if !e.is_file() {
                continue;
            }
            let Some(rel) = e.name().ok().and_then(|n| safe_rel(&n)) else { continue };
            let dst = tmp.join(rel);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::io::copy(&mut e, &mut std::fs::File::create(&dst)?)?;
        }
        // 설정
        let mut st: Value = serde_json::from_slice(&std::fs::read(tmp.join("settings.json")).map_err(|_| bad())?)?;
        expand(&mut st, &dir);
        for k in LOCAL_KEYS {
            if let Some(v) = local.get(*k) {
                st[*k] = v.clone();
            }
        }
        st["activeCueId"] = manifest["cueId"].clone();
        st["hymnFolders"] = json!([{ "name": tr("예배 세트"), "path": dir.join("files").to_string_lossy() }]);
        st["telemetry"] = json!(false);
        st["autoUpdate"] = json!(false);
        std::fs::write(tmp.join("settings.json"), serde_json::to_string_pretty(&st)?)?;
        // 큐시트 · 바구니
        {
            let c = rusqlite::Connection::open(tmp.join("bible.db")).map_err(|_| bad())?;
            for (table, key) in [("Cuesheets", "id"), ("CueBaskets", "cue_id")] {
                let rows: Vec<(String, String)> = match c.prepare(&format!("SELECT {key}, items FROM {table}")) {
                    Ok(mut s) => s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|x| x.ok()).collect(),
                    Err(_) => continue,
                };
                for (id, items) in rows {
                    let mut v: Value = serde_json::from_str(&items)?;
                    expand(&mut v, &dir);
                    c.execute(&format!("UPDATE {table} SET items = ? WHERE {key} = ?"), [v.to_string(), id])?;
                }
            }
        }
        // 찬송가 그림의 meta.json (PPT 보다 늦게 써야 '오래된 캐시' 로 보지 않는다)
        for e in std::fs::read_dir(tmp.join("hymn-cache")).into_iter().flatten().flatten() {
            let mf = e.path().join("meta.json");
            let Ok(t) = std::fs::read_to_string(&mf) else { continue };
            if let Ok(mut m) = serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) {
                expand(&mut m, &dir);
                std::fs::write(&mf, m.to_string())?;
            }
        }
        std::fs::rename(&tmp, &dir)?;
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(json!({ "dir": dir.to_string_lossy(), "name": manifest["name"], "warnings": manifest["warnings"] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wp-set-{tag}-{}-{}", std::process::id(), crate::util::now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn core_at(d: &Path) -> Core {
        if !d.join("bible.db").exists() {
            std::fs::write(d.join("bible.db"), b"").unwrap();
        }
        Core::open(d.to_path_buf(), d.to_path_buf(), None).unwrap()
    }

    /// PC1 의 큐시트(밖에 있는 그림 · media 그림 · 가사)를 세트로 → PC1 자료를 지워도 PC2 에서 열린다
    #[test]
    fn set_opens_without_the_original_folders() {
        let pc1 = tmpdir("pc1");
        let outside = tmpdir("outside");
        let pc2 = tmpdir("pc2");
        let usb = tmpdir("usb");
        std::fs::write(outside.join("배경 그림.png"), b"png-outside").unwrap();
        let file = usb.join(format!("주일.{EXT}"));
        {
            let mut c = core_at(&pc1);
            std::fs::write(c.media_dir.join("logo.png"), b"png-logo").unwrap();
            c.settings.update(|d| {
                d["logoScreenImage"] = json!("/media/logo.png");
                d["remote"]["pin"] = json!("999999");
            });
            c.new_cue("주일").unwrap();
            let mut img = crate::core::new_item("image", "그림");
            img["image"] = json!(crate::library::file_url(&outside.join("배경 그림.png")));
            c.add_item(img, None);
            let mut song = crate::core::new_item("song", "지어낸 노래");
            song["lyrics"] = json!("[G]첫 줄 가사\n둘째 줄");
            c.add_item(song, None);
            let mut yt = crate::core::new_item("video", "영상");
            yt["file"] = json!("https://youtu.be/dQw4w9WgXcQ");
            c.add_item(yt, None);
            c.new_cue("다른 큐시트").unwrap();
            let id = c.cues.iter().find(|x| x.name == "주일").unwrap().id.clone();
            c.open_cue(&id);
            let p = plan(&c).unwrap();
            assert!(p.warnings.iter().any(|w| w.contains("유튜브")), "{:?}", p.warnings);
            write(&p, &file).unwrap();
        }
        std::fs::remove_dir_all(&pc1).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();

        let mine = {
            let mut c = core_at(&pc2);
            c.new_cue("이 PC 큐시트").unwrap();
            c.settings.update(|d| d["port"] = json!(40001));
            c.settings.get().clone()
        };
        let r = open_set(&pc2, &file, &mine).unwrap();
        let dir = PathBuf::from(r["dir"].as_str().unwrap());
        assert!(dir.starts_with(pc2.join("sets")));
        let mut s = core_at(&dir);
        assert_eq!(s.cues.len(), 1);
        assert_eq!(s.cue.as_ref().unwrap().name, "주일");
        assert_eq!(s.settings.get()["port"], 40001);
        assert!(!s.settings.get().to_string().contains("999999"), "PIN 은 옮기지 않는다");
        let url = s.cue.as_ref().unwrap().items[0]["image"].as_str().unwrap().to_string();
        let path = PathBuf::from(crate::lan::pct_decode(url.strip_prefix("/lib/file?p=").unwrap()));
        assert!(path.starts_with(&dir));
        assert_eq!(std::fs::read(path).unwrap(), b"png-outside");
        assert_eq!(std::fs::read(s.media_dir.join("logo.png")).unwrap(), b"png-logo");
        assert!(s.send_item(1), "가사 순서 송출");
        // 이 PC 의 자료는 그대로
        let c = core_at(&pc2);
        assert_eq!(c.cues.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["이 PC 큐시트"]);
        assert!(open_set(&pc2, &pc2.join("bible.db"), &mine).is_err());
        drop((s, c));
        let _ = std::fs::remove_dir_all(&pc2);
        let _ = std::fs::remove_dir_all(&usb);
    }

    /// 찬송가 PPT: 만들어 둔 그림(hymn-cache)이 따라가서, 원본이 없어도 다시 만들지 않고 송출된다
    #[test]
    fn hymn_ppt_images_travel_with_the_set() {
        let pc1 = tmpdir("h1");
        let hymns = tmpdir("hfolder");
        let pc2 = tmpdir("h2");
        let usb = tmpdir("husb");
        let ppt = hymns.join("001 지어낸 찬송.pptx");
        std::fs::write(&ppt, b"fake-ppt").unwrap();
        let file = usb.join(format!("찬송.{EXT}"));
        let key = "0123456789abcdef";
        {
            let mut c = core_at(&pc1);
            c.settings.update(|d| d["hymnFolders"] = json!([{ "name": "찬송", "path": hymns.to_string_lossy() }]));
            let cache = pc1.join("hymn-cache").join(key);
            std::fs::create_dir_all(&cache).unwrap();
            std::fs::write(cache.join("slide-001.png"), b"slide-png").unwrap();
            let meta = json!({ "key": key, "file": ppt.to_string_lossy(), "mode": "slides", "slides": [format!("/hymn/{key}/slide-001.png")], "slideTexts": ["가"], "scores": [], "texts": [] });
            std::fs::write(cache.join("meta.json"), meta.to_string()).unwrap();
            c.new_cue("찬송").unwrap();
            let mut it = crate::core::new_item("hymn", "1장 지어낸 찬송");
            it["file"] = json!(ppt.to_string_lossy());
            it["number"] = json!(1);
            c.add_item(it, None);
            write(&plan(&c).unwrap(), &file).unwrap();
        }
        std::fs::remove_dir_all(&pc1).unwrap();
        std::fs::remove_dir_all(&hymns).unwrap();
        let r = open_set(&pc2, &file, &json!({})).unwrap();
        let dir = PathBuf::from(r["dir"].as_str().unwrap());
        let mut s = core_at(&dir);
        assert!(s.send_item(0), "{:?}", s.toast);
        let live = s.pres.live_state();
        assert_eq!(live["slide"]["image"], format!("/hymn/{key}/slide-001.png"));
        assert_eq!(std::fs::read(crate::hymns::cache_path(&s, key, "slide-001.png").unwrap()).unwrap(), b"slide-png");
        drop(s);
        let _ = std::fs::remove_dir_all(&pc2);
        let _ = std::fs::remove_dir_all(&usb);
    }

    #[test]
    fn unsafe_names_are_rejected() {
        for bad in ["../x", "a/../../x", "C:/x", ""] {
            assert!(safe_rel(bad).is_none(), "{bad}");
        }
        assert!(safe_rel("files/1/a.png").is_some());
    }
}
