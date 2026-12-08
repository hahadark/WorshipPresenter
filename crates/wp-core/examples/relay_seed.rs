//! 리모컨 중계 점검(tools/relay/e2e.js)용 가짜 큐시트: `cargo run -p wp-core --example relay_seed -- <빈 자료 폴더>`
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("자료 폴더"));
    std::fs::create_dir_all(&dir)?;
    anyhow::ensure!(!dir.join("bible.db").exists(), "빈 폴더를 주세요 (있는 자료는 건드리지 않음)");
    std::fs::write(dir.join("bible.db"), b"")?;
    let mut c = wp_core::core::Core::open(dir.clone(), dir.clone(), None)?;
    c.new_cue("○○교회 주일예배 (점검)")?;
    c.add_item(wp_core::core::new_item("title", "예배로 부름"), None);
    let mut song = wp_core::core::new_item("song", "찬양 (점검용 가사)");
    song["lyrics"] = json!("[1절]\n첫째 장 시험 가사입니다\n홍길동 성도와 함께\n\n[2절]\n둘째 장 시험 가사입니다\n넘기기를 확인합니다\n\n[후렴]\n셋째 장 시험 가사입니다\n끝까지 잘 갑니다");
    c.add_item(song, None);
    c.add_item(wp_core::core::new_item("title", "설교"), None);
    c.settings.update(|d| {
        d["port"] = json!(47921);
        d["autoUpdate"] = json!(false);
        d["telemetry"] = json!(false);
        d["globalShortcuts"] = json!(false);
        d["startupCheck"] = json!(false);
        d["output"]["autoOnSend"] = json!(false);
        d["remote"]["enabled"] = json!(false);
        d["remote"]["relay"]["enabled"] = json!(true);
    });
    c.settings.save_if_dirty()?;
    println!("ok");
    Ok(())
}
