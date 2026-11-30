//! Antigravity CLI(`agy`, Gemini 구독)를 창 없이 한 번 불러 답(JSON) 하나를 받는다 — AI 채팅 슬라이드 고치기(slidechat.rs)용.
//!
//! 실행 · 시간 제한 · 프로세스 묶음 끝내기 · 한도 문구 틀은 신학서재 `theolib-core/src/studycli.rs`(GPL-3.0-or-later,
//! 사관님 허락 2026-11-30)에서 옮겼고, agy 를 부르는 부분은 새로 썼다 (신학서재에는 agy 경로가 없음).
//!
//! - 빈 임시 폴더에서 실행한다. 도구 허락을 자동으로 주는 옵션(`--dangerously-skip-permissions`)은 쓰지 않는다.
//! - 답 모양은 `--json-schema` 로 고정한다 (그래도 부르는 쪽 검사기를 한 번 더 거친다).
//! - 말 · 맥락은 표준 입력(`--input-format stream-json`)으로 넘긴다 — 윈도우 명령줄 길이(약 3.2만 자)에 걸리지 않게.
//! - 한 번마다 대화 기록이 약 0.5MB 남으므로, 답을 받은 뒤 **그 대화 id 만** `agy conversations clean -y <id>` 로 지운다.
//!   id 가 UUID 모양이 아니면 지우기를 부르지 않는다 (id 없이 부르면 다른 대화까지 지울 수 있음).
//! - 한도 · 로그인 안 됨 · 없음은 따로 알려 준다 → 부르는 쪽이 오픈라우터로 넘길지 정한다.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 기본 모델 (사관님 확정 2026-11-30: 실측 24/24 · 8~11초)
pub const DEFAULT_MODEL: &str = "gemini-4-hydrogen-low";
/// AI 설정에서 고를 수 있는 구독 모델 (값, 화면 이름)
pub const MODELS: [(&str, &str); 2] = [("gemini-4-hydrogen-low", "Gemini 4 Hydrogen (Low)"), ("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)")];

/// 한도 문구 (studycli.rs LIMIT_PATTERNS + agy 1.5.20 실측 'Individual quota reached' · RESOURCE_EXHAUSTED · 429)
const LIMIT_PATTERNS: [&str; 15] = [
    "usage limit",
    "rate limit",
    "limit reached",
    "hit your limit",
    "5-hour",
    "weekly limit",
    "reset at",
    "resets at",
    "resets in",
    "overloaded",
    "credit balance",
    "quota",
    "resource_exhausted",
    "code 429",
    "\"error_code\":429",
];

/// 로그인 안 됨 문구
const LOGIN_PATTERNS: [&str; 9] = ["not logged in", "not signed in", "please log in", "please sign in", "login required", "unauthenticated", "authentication", "sign in with", "code 401"];

/// 실패 종류 — 부르는 쪽이 오픈라우터로 넘길지(없음 · 로그인 · 한도) 정한다
#[derive(Debug, Clone, PartialEq)]
pub enum AgyErr {
    /// 이 PC 에 agy 가 없음
    NotFound,
    /// 로그인 안 됨 · 만료
    NotLoggedIn(String),
    /// 구독 사용 한도
    Limit(String),
    /// 시간 제한 안에 답이 없음 (느리기만 함 — 자동으로 넘기지 않음)
    Timeout,
    /// 그 밖의 실패
    Failed(String),
}

impl AgyErr {
    /// 오픈라우터로 넘겨도 되는 실패인가 (사관님 결정: 한도 · CLI 없음 · 로그인 안 됨만)
    pub fn falls_back(&self) -> bool {
        matches!(self, AgyErr::NotFound | AgyErr::NotLoggedIn(_) | AgyErr::Limit(_))
    }
    pub fn message(&self) -> String {
        use crate::i18n::{tr, tr_args};
        match self {
            AgyErr::NotFound => tr("Antigravity CLI(agy)를 찾지 못했습니다."),
            AgyErr::NotLoggedIn(m) => tr_args("Antigravity CLI 에 로그인되어 있지 않습니다. {1}", &[m]),
            AgyErr::Limit(m) => tr_args("Gemini 구독 사용 한도에 걸렸습니다. {1}", &[m]),
            AgyErr::Timeout => tr("답이 늦습니다."),
            AgyErr::Failed(m) => m.clone(),
        }
    }
}

/// 답 하나
#[derive(Debug, Clone)]
pub struct AgyOut {
    /// 답 모양(--json-schema)대로 받은 값
    pub value: Value,
    /// 부르고 받기까지 걸린 시간 (초)
    pub secs: f64,
    pub usage: Value,
    pub conversation_id: String,
}

/// 지금 돌고 있는 agy 프로세스 번호 (프로그램을 끌 때 묶음째 끝냄)
static RUNNING: AtomicU32 = AtomicU32::new(0);

/// agy 실행 파일 찾기: 환경변수 WP_AGY(점검용) → PATH → %LOCALAPPDATA%\agy\bin\agy.exe → ~/.local/bin/agy.
/// Antigravity 앱(%LOCALAPPDATA%\Programs\Antigravity\bin)은 편집기라서 보지 않는다.
pub fn find() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WP_AGY") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let exe = if cfg!(windows) { "agy.exe" } else { "agy" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("agy").join("bin"));
    }
    if let Some(h) = dirs::home_dir() {
        dirs.push(h.join(".local").join("bin"));
        dirs.push(h.join(".agy").join("bin"));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file() && !p.to_string_lossy().to_lowercase().contains("programs\\antigravity"))
}

/// `agy --version` (찾지 못하면 None) — AI 설정의 연결 상태 표시
pub fn version(path: &Path) -> Option<String> {
    let mut cmd = new_command(path);
    cmd.arg("--version");
    let (out, _) = run_collect(cmd, None, 8, &AtomicBool::new(false)).ok()?;
    out.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(not(windows))]
    let _ = cmd;
}

/// `.cmd`/`.bat` 이면 `cmd /c` 로 감싼다 (점검용 가짜 agy)
fn new_command(path: &Path) -> Command {
    let script = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut c = if script {
        let mut c = Command::new("cmd");
        c.arg("/c").arg(path);
        c
    } else {
        Command::new(path)
    };
    apply_no_window(&mut c);
    c
}

/// 프로세스 묶음 끝내기 (studycli.rs kill_tree)
fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.arg("/T").arg("/F").arg("/PID").arg(pid.to_string());
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        apply_no_window(&mut c);
        let _ = c.status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
    }
}

/// 프로그램을 끌 때: 돌고 있는 agy 가 있으면 묶음째 끝낸다
pub fn kill_running() {
    let pid = RUNNING.swap(0, Ordering::SeqCst);
    if pid != 0 {
        kill_tree(pid);
    }
    wait_cleanups(Duration::from_secs(3));
}

fn spawn_line_reader<R: Read + Send + 'static>(reader: R) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut br = BufReader::new(reader);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match br.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let s = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                    if tx.send(s).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}

fn child_running(c: &mut Child) -> bool {
    matches!(c.try_wait(), Ok(None))
}

/// 자식 프로세스를 돌려 stdout · stderr 를 모은다 (studycli.rs run_collect). stdin 은 따로 쓰고 닫는다
fn run_collect(mut cmd: Command, stdin_text: Option<String>, timeout_s: u64, cancel: &AtomicBool) -> Result<(String, String), AgyErr> {
    cmd.stdin(if stdin_text.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { AgyErr::NotFound } else { AgyErr::Failed(format!("agy 를 실행할 수 없습니다: {e}")) })?;
    RUNNING.store(child.id(), Ordering::SeqCst);
    if let (Some(mut si), Some(t)) = (child.stdin.take(), stdin_text) {
        thread::spawn(move || {
            let _ = si.write_all(t.as_bytes());
            let _ = si.flush();
            // 여기서 si 가 닫혀야 agy 가 입력 끝을 안다
        });
    }
    let out_rx = child.stdout.take().map(spawn_line_reader);
    let err_rx = child.stderr.take().map(spawn_line_reader);
    let (mut out, mut err): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let started = Instant::now();
    let result = loop {
        if let Some(rx) = &out_rx {
            while let Ok(l) = rx.try_recv() {
                out.push(l);
            }
        }
        if let Some(rx) = &err_rx {
            while let Ok(l) = rx.try_recv() {
                err.push(l);
            }
        }
        if cancel.load(Ordering::Relaxed) {
            kill_tree(child.id());
            let _ = child.wait();
            break Err(AgyErr::Failed(crate::i18n::tr("멈췄습니다.")));
        }
        if started.elapsed() > Duration::from_secs(timeout_s) {
            kill_tree(child.id());
            let _ = child.wait();
            break Err(AgyErr::Timeout);
        }
        if !child_running(&mut child) {
            break Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    };
    let _ = RUNNING.compare_exchange(child.id(), 0, Ordering::SeqCst, Ordering::SeqCst);
    result?;
    let _ = child.wait();
    for (rx, buf) in [(&out_rx, &mut out), (&err_rx, &mut err)] {
        if let Some(rx) = rx {
            while let Ok(l) = rx.recv_timeout(Duration::from_millis(500)) {
                buf.push(l);
            }
        }
    }
    Ok((out.join("\n"), err.join("\n")))
}

fn looks_like(text: &str, pats: &[&str]) -> bool {
    let l = text.to_lowercase();
    pats.iter().any(|p| l.contains(p))
}

/// 실패 글 → 종류
pub fn classify(text: &str) -> AgyErr {
    let short: String = text.trim().chars().take(240).collect();
    if looks_like(text, &LIMIT_PATTERNS) {
        AgyErr::Limit(short)
    } else if looks_like(text, &LOGIN_PATTERNS) {
        AgyErr::NotLoggedIn(short)
    } else {
        AgyErr::Failed(if short.is_empty() { crate::i18n::tr("Antigravity CLI 가 답을 주지 않았습니다.") } else { short })
    }
}

/// UUID 모양인가 (대화 지우기 전에 꼭 본다)
pub fn is_conversation_id(id: &str) -> bool {
    id.len() == 36 && id.chars().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// 지우는 중인 대화 수 (프로그램을 끌 때 기다림)
static CLEANING: AtomicU32 = AtomicU32::new(0);

/// 대화 지우기가 끝나기를 기다린다 (최대 timeout). 프로그램을 끌 때 · 실제 점검 끝에
pub fn wait_cleanups(timeout: Duration) {
    let t0 = Instant::now();
    while CLEANING.load(Ordering::SeqCst) > 0 && t0.elapsed() < timeout {
        thread::sleep(Duration::from_millis(50));
    }
}

/// 그 대화 하나만 지운다 (따로 도는 스레드에서, 답을 기다리게 하지 않음 — 약 0.4초)
pub fn clean_conversation(path: &Path, id: &str) {
    if !is_conversation_id(id) {
        return;
    }
    let (path, id) = (path.to_path_buf(), id.to_string());
    CLEANING.fetch_add(1, Ordering::SeqCst);
    thread::spawn(move || {
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                CLEANING.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let _done = Done;
        let mut cmd = new_command(&path);
        cmd.arg("conversations").arg("clean").arg("-y").arg(&id);
        match run_collect(cmd, None, 20, &AtomicBool::new(false)) {
            Ok((o, _)) => log::info!(target: "slidechat", "agy 대화 지움 {id}: {}", o.lines().last().unwrap_or("")),
            Err(e) => log::warn!(target: "slidechat", "agy 대화 지우기 실패 {id}: {e:?}"),
        }
    });
}

/// 답 글에서 JSON 꺼내기 (```json 코드 블록도)
fn parse_loose(t: &str) -> Option<Value> {
    let t = t.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Some(v);
    }
    let a = t.find('{')?;
    let b = t.rfind('}')?;
    serde_json::from_str(&t[a..=b]).ok()
}

/// result 하나 → 답 또는 실패. stderr 의 AGY_ERROR 줄도 본다
pub fn read_result(result: &Value, stderr: &str) -> Result<(Value, Value, String), AgyErr> {
    let conv = result["conversation_id"].as_str().unwrap_or("").to_string();
    if result["status"] != "SUCCESS" {
        let err = format!("{} {}", result["error"].as_str().unwrap_or(""), stderr);
        return Err(classify(&err));
    }
    let v = match &result["structured_output"] {
        Value::Object(_) => result["structured_output"].clone(),
        Value::String(s) => parse_loose(s).unwrap_or(Value::Null),
        _ => parse_loose(result["response"].as_str().unwrap_or("")).unwrap_or(Value::Null),
    };
    if !v.is_object() {
        return Err(AgyErr::Failed(crate::i18n::tr("Antigravity CLI 의 답이 정해진 모양이 아닙니다.")));
    }
    Ok((v, result["usage"].clone(), conv))
}

/// stdout 전체에서 result 찾기: `--output-format json` 이면 통째로 하나, stream-json 이면 {"event":"result","result":{…}} 줄
pub fn find_result(stdout: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(stdout.trim()) {
        if v.get("status").is_some() {
            return Some(v);
        }
    }
    stdout.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).find_map(|v| if v["event"] == "result" { Some(v["result"].clone()) } else if v.get("status").is_some() && v.get("conversation_id").is_some() { Some(v) } else { None })
}

/// stream-json 의 init 줄에서 대화 id (실패해도 지우기 위해)
fn init_conversation(stdout: &str) -> String {
    stdout.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).find_map(|v| v["init"]["conversation_id"].as_str().or(v["conversation_id"].as_str()).map(String::from)).unwrap_or_default()
}

/// 한 번 묻기. prompt 는 표준 입력으로, 답 모양은 schema 로 고정. 빈 임시 폴더에서 실행하고 끝나면 대화 기록을 지운다
pub fn run(path: &Path, model: &str, prompt: &str, schema: &Value, timeout_s: u64, cancel: &AtomicBool) -> Result<AgyOut, AgyErr> {
    if !path.is_file() {
        return Err(AgyErr::NotFound);
    }
    let tag = crate::util::short_id("agy");
    let base = std::env::temp_dir().join("wp-slidechat");
    let work = base.join(&tag); // 빈 폴더 (agy 가 일하는 곳)
    let schema_file = base.join(format!("{tag}-schema.json"));
    std::fs::create_dir_all(&work).map_err(|e| AgyErr::Failed(format!("임시 폴더를 만들 수 없습니다: {e}")))?;
    std::fs::write(&schema_file, schema.to_string()).map_err(|e| AgyErr::Failed(format!("답 모양 파일을 쓸 수 없습니다: {e}")))?;
    let mut cmd = new_command(path);
    let model = if model.trim().is_empty() { DEFAULT_MODEL } else { model.trim() };
    cmd.arg("--model").arg(model);
    cmd.arg("--json-schema").arg(&schema_file);
    cmd.arg("--input-format").arg("stream-json").arg("--output-format").arg("stream-json");
    cmd.arg("--disable-slash-commands");
    cmd.arg("--print-timeout").arg(format!("{timeout_s}s"));
    cmd.arg("-p="); // 말은 표준 입력으로 (stream-json)
    cmd.current_dir(&work);
    let line = json!({ "event": "user", "message": { "content": prompt } }).to_string() + "\n";
    let t0 = Instant::now();
    let r = run_collect(cmd, Some(line), timeout_s + 5, cancel);
    let secs = t0.elapsed().as_secs_f64();
    let _ = std::fs::remove_file(&schema_file);
    let _ = std::fs::remove_dir_all(&work);
    let (out, err) = r?;
    let result = find_result(&out);
    let conv = result.as_ref().and_then(|r| r["conversation_id"].as_str().map(String::from)).filter(|x| !x.is_empty()).unwrap_or_else(|| init_conversation(&out));
    clean_conversation(path, &conv);
    let Some(result) = result else {
        return Err(if err.trim().is_empty() { AgyErr::Failed(crate::i18n::tr("Antigravity CLI 가 답을 주지 않았습니다.")) } else { classify(&err) });
    };
    if result["finished_reason"] == "print_timeout" {
        return Err(AgyErr::Timeout);
    }
    let (value, usage, conversation_id) = read_result(&result, &err)?;
    Ok(AgyOut { value, secs, usage, conversation_id })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_limit_login_other() {
        // 2026-11-30 실측 문구
        assert!(matches!(classify("Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 4h4m5s."), AgyErr::Limit(_)));
        assert!(matches!(classify("AGY_ERROR: {\"status\":\"RESOURCE_EXHAUSTED\",\"error_code\":429}"), AgyErr::Limit(_)));
        assert!(matches!(classify("Error: not logged in. Run agy to sign in"), AgyErr::NotLoggedIn(_)));
        assert!(matches!(classify("something odd"), AgyErr::Failed(_)));
        assert!(AgyErr::Limit("x".into()).falls_back() && AgyErr::NotFound.falls_back() && AgyErr::NotLoggedIn("".into()).falls_back());
        assert!(!AgyErr::Timeout.falls_back() && !AgyErr::Failed("x".into()).falls_back(), "느리기만 할 때는 넘기지 않음 (사관님 결정)");
    }

    #[test]
    fn conversation_id_guard() {
        assert!(is_conversation_id("417ba5d0-cff3-4a57-9a84-40c3c26d94a5"));
        assert!(!is_conversation_id(""));
        assert!(!is_conversation_id("--older-than"));
        assert!(!is_conversation_id("417ba5d0-cff3-4a57-9a84-40c3c26d94a5 extra"));
    }

    #[test]
    fn read_results() {
        // --output-format json (README 실측 모양)
        let out = r#"{"conversation_id":"417ba5d0-cff3-4a57-9a84-40c3c26d94a5","status":"SUCCESS","response":"","structured_output":{"calls":[{"tool":"set_key","item":"i9","key":"A"}]},"usage":{"total_tokens":12}}"#;
        let r = find_result(out).unwrap();
        let (v, u, c) = read_result(&r, "").unwrap();
        assert_eq!(v["calls"][0]["key"], "A");
        assert_eq!(u["total_tokens"], 12);
        assert!(is_conversation_id(&c));
        // stream-json: init 줄 · 한도 실패 (2026-11-30 실측)
        let out = "{\"event\":\"init\",\"conversation_id\":\"b57633ff-5436-4619-8d25-ef4cea953414\",\"init\":{\"model\":\"m\"}}\n{\"event\":\"result\",\"result\":{\"conversation_id\":\"b57633ff-5436-4619-8d25-ef4cea953414\",\"status\":\"ERROR\",\"error\":\"Individual quota reached. Resets in 4h4m5s.\",\"finished_reason\":\"error\"}}";
        assert_eq!(init_conversation(out), "b57633ff-5436-4619-8d25-ef4cea953414");
        let r = find_result(out).unwrap();
        assert!(matches!(read_result(&r, ""), Err(AgyErr::Limit(_))));
        // 답이 글로만 왔을 때 (structured_output 없음) 코드 블록에서 읽음
        let r = json!({"status":"SUCCESS","response":"```json\n{\"calls\":[]}\n```","conversation_id":""});
        assert_eq!(read_result(&r, "").unwrap().0, json!({"calls":[]}));
        assert!(read_result(&json!({"status":"SUCCESS","response":"모르겠어요"}), "").is_err());
    }

    /// 가짜 agy(.cmd)로: 한도 · 성공 · 늦음 · 없음 (실제 구독을 쓰지 않음)
    #[cfg(windows)]
    #[test]
    fn fake_agy_runs() {
        let dir = std::env::temp_dir().join(format!("wp-agy-fake-{}", crate::util::short_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("ok.cmd");
        std::fs::write(&ok, "@echo off\r\nmore > nul\r\necho {\"event\":\"result\",\"result\":{\"conversation_id\":\"\",\"status\":\"SUCCESS\",\"structured_output\":{\"calls\":[{\"tool\":\"ask_user\",\"message\":\"hi\"}]}}}\r\n").unwrap();
        let r = run(&ok, "", "말", &json!({"type":"object"}), 20, &AtomicBool::new(false)).unwrap();
        assert_eq!(r.value["calls"][0]["tool"], "ask_user");
        let lim = dir.join("limit.cmd");
        std::fs::write(&lim, "@echo off\r\nmore > nul\r\necho error: Individual quota reached. Resets in 4h. 1>&2\r\nexit /b 1\r\n").unwrap();
        assert!(matches!(run(&lim, "", "말", &json!({}), 20, &AtomicBool::new(false)), Err(AgyErr::Limit(_))));
        let slow = dir.join("slow.cmd");
        std::fs::write(&slow, "@echo off\r\nping -n 30 127.0.0.1 > nul\r\n").unwrap();
        let t = Instant::now();
        assert_eq!(run(&slow, "", "말", &json!({}), 1, &AtomicBool::new(false)).unwrap_err(), AgyErr::Timeout);
        assert!(t.elapsed() < Duration::from_secs(15), "시간 제한에서 끝냄");
        assert_eq!(RUNNING.load(Ordering::SeqCst), 0, "끝난 프로세스는 기억하지 않음");
        assert_eq!(run(&dir.join("none.exe"), "", "말", &json!({}), 5, &AtomicBool::new(false)).unwrap_err(), AgyErr::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
