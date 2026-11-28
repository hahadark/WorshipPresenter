//! [트랙 A] .pptx/.ppsx → 캐시 폴더 (Electron 판 pptxbuild.js 의 직접 쓴 파서 경로)
//!   slide-NNN.svg / .png      슬라이드 그림 (PowerPoint 없이 '화면 그대로' 슬라이드)
//!   slide-NNN-bg.svg / .png   꺼낸 요소를 뺀 배경 그림
//!   slide-NNN-eMM.svg         요소 하나짜리 그림 (선·그라데이션·특수 모양)
//!   media-N.ext               PPT 안의 그림 그대로 (SVG 는 이 이름을 href 로 — 서버가 보낼 때 data: 로 넣음)
//!   layers.json               { v:4, w, h, engine:'rs', bgs, slides:[[요소…]], hide:{}, texts }
//!   meta.json                 hymns 캐시 모양 (mode 'pptx')

use super::svg::{element_svg, slide_svg};
use super::{slide_text, Doc, Fill, Shape};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn ext_of(part: &str) -> String {
    part.split('#').next().unwrap_or("").rsplit('.').next().unwrap_or("").to_lowercase()
}

/// 그림 효과(mod.rs blip_fx 가 적은 것)를 칠한 PNG. 읽을 수 없는 그림(svg 등)이면 None → 원본 그대로
pub fn apply_fx(bytes: &[u8], spec: &str) -> Option<Vec<u8>> {
    let mut img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let hex = |h: &str| -> Option<[f32; 3]> {
        let v = u32::from_str_radix(h, 16).ok()?;
        Some([(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32])
    };
    let lum = |p: &[u8; 4]| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
    for op in spec.split(';') {
        let (name, arg) = op.split_once('=').unwrap_or((op, ""));
        let a: Vec<&str> = arg.split(',').collect();
        match name {
            "gray" => {
                for p in img.pixels_mut() {
                    let l = (lum(&p.0) * 255.0).round() as u8;
                    p.0 = [l, l, l, p.0[3]];
                }
            }
            "bi" => {
                let t: f32 = a.first().and_then(|x| x.parse().ok()).unwrap_or(0.5);
                for p in img.pixels_mut() {
                    let l = if lum(&p.0) >= t { 255 } else { 0 };
                    p.0 = [l, l, l, p.0[3]];
                }
            }
            // 어두운 곳은 첫 색, 밝은 곳은 둘째 색
            "duo" => {
                let (Some(c1), Some(c2)) = (a.first().and_then(|x| hex(x)), a.get(1).and_then(|x| hex(x))) else { continue };
                for p in img.pixels_mut() {
                    let l = lum(&p.0);
                    for i in 0..3 {
                        p.0[i] = (c1[i] + (c2[i] - c1[i]) * l).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            "lum" => {
                let b: f32 = a.first().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                let k: f32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
                // 대비: -1 이면 회색 한 색, +1 에 가까울수록 가파르게. 밝기: 그만큼 더함
                let g = if k >= 0.0 { 1.0 / (1.0 - k).max(0.001) } else { 1.0 + k };
                for p in img.pixels_mut() {
                    for i in 0..3 {
                        let v = p.0[i] as f32 / 255.0;
                        p.0[i] = (((v - 0.5) * g + 0.5 + b) * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            // 한 색을 다른 색(대개 투명)으로
            "chg" => {
                let (Some(f), Some(t)) = (a.first().and_then(|x| hex(x)), a.get(1).and_then(|x| hex(x))) else { continue };
                let ta: f32 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(1.0);
                for p in img.pixels_mut() {
                    if (0..3).all(|i| (p.0[i] as f32 - f[i]).abs() <= 2.0) {
                        p.0 = [t[0] as u8, t[1] as u8, t[2] as u8, (p.0[3] as f32 * ta).round() as u8];
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}
fn ok_ext(e: &str) -> bool {
    matches!(e, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg")
}

/// 글상자 기록 (pptlayers 가 편집기 글상자로 바꾼다)
fn text_record(sh: &Shape) -> Option<Value> {
    let t = sh.text.as_ref()?;
    let runs: Vec<&super::Run> = t.paras.iter().flat_map(|p| p.runs.iter()).filter(|r| !r.br && !r.text.trim().is_empty()).collect();
    let main = runs.iter().max_by_key(|r| r.text.trim().chars().count())?;
    let first = t.paras.iter().find(|p| p.runs.iter().any(|r| !r.text.trim().is_empty())).unwrap_or(&t.paras[0]);
    let mut lh = match (first.ln_spc_pct, first.ln_spc_pts) {
        (Some(p), _) => p,
        (_, Some(pts)) if main.sz > 0.0 => pts / main.sz / 1.2,
        _ => 0.0,
    };
    let tps: Vec<&super::Para> = t.paras.iter().filter(|p| p.runs.iter().any(|r| !r.br && !r.text.trim().is_empty())).collect();
    if tps.len() > 1 && main.sz > 0.0 {
        let gaps: Vec<f64> = (1..tps.len()).map(|i| tps[i].spc_bef + tps[i - 1].spc_aft).collect();
        let avg = gaps.iter().sum::<f64>() / gaps.len() as f64;
        let short = tps.iter().filter(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>().trim().chars().count() <= 40).count() as f64 / tps.len() as f64;
        if avg > 0.0 && short >= 0.6 {
            lh = if lh > 0.0 { lh } else { 1.0 } + (avg / main.sz / 1.2).min(1.5);
        }
    }
    let align = match first.algn.as_str() { "ctr" | "dist" => 2, "r" => 3, _ => 1 };
    let anchor = match t.body.anchor.as_str() { "ctr" => 3, "b" => 4, _ => 1 };
    Some(json!({
        "kind": "text", "id": sh.id, "l": r2(sh.x), "t": r2(sh.y), "w": r2(sh.w), "h": r2(sh.h),
        "text": t.lines().join("\n").trim_end(), "size": r2(if main.sz > 0.0 { main.sz } else { 18.0 }), "bold": main.b, "italic": main.i,
        "color": main.color.map(|c| c.hex()).unwrap_or("#000000".into()), "font": main.latin, "fontEa": main.ea, "align": align, "anchor": anchor,
        "ml": r2(t.body.l_ins), "mr": r2(t.body.r_ins), "mt": r2(t.body.t_ins), "mb": r2(t.body.b_ins), "lh": r2(lh), "wrap": if t.body.wrap { 1 } else { 0 },
    }))
}

/// 도형을 어떻게 다룰지: skip · bg · text · pic · shape · element
pub fn classify(sh: &Shape, pkg_has: &dyn Fn(&str) -> bool) -> &'static str {
    if sh.origin != "slide" {
        return "bg";
    }
    if sh.rot % 360.0 != 0.0 || sh.in_rot_group {
        return "bg";
    }
    if sh.ph.as_ref().is_some_and(|p| ["sldNum", "ftr", "dt"].contains(&p.ty.as_str())) {
        return "bg";
    }
    if ["table", "chart", "diagram", "graphic", "ole"].contains(&sh.kind.as_str()) {
        return if (sh.kind == "chart" && sh.chart.is_none() || sh.kind == "graphic") && sh.pic.is_none() { "skip" } else { "bg" }; // [트랙 A] 읽은 차트는 배경에 그림
    }
    let has_text = sh.text.as_ref().is_some_and(|t| t.has_text);
    if has_text && sh.text.as_ref().is_some_and(|t| t.body.vert != "horz") {
        return "bg";
    }
    if sh.kind == "pic" {
        let Some(Fill::Blip { part, .. }) = &sh.pic else { return "skip" };
        let ok = part.as_deref().is_some_and(|p| ok_ext(&ext_of(p)) && pkg_has(p));
        if !ok || sh.flip_h || sh.flip_v {
            return "bg";
        }
        if !sh.prst.is_empty() && sh.prst != "rect" {
            return "element";
        }
        return "pic";
    }
    let body = sh.fill.is_some() || sh.line.is_some();
    if !body {
        return if has_text { "text" } else { "skip" };
    }
    if sh.flip_h || sh.flip_v {
        return "bg";
    }
    if ["rect", "roundRect", "ellipse", "flowChartProcess", "flowChartConnector"].contains(&sh.prst.as_str()) && matches!(sh.fill, Some(Fill::Solid(_))) && sh.line.is_none() {
        return "shape";
    }
    "element"
}

static FONTDB: Lazy<Arc<resvg::usvg::fontdb::Database>> = Lazy::new(|| {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    db.set_sans_serif_family("Malgun Gothic");
    Arc::new(db)
});

/// 시스템 글꼴 목록을 미리 읽어 둔다 (처음 그리기가 몇 초 늦어지지 않게, 시작할 때 백그라운드에서)
pub fn warm_fonts() {
    std::thread::Builder::new().name("font-warm".into()).spawn(|| {
        let t0 = web_time::Instant::now();
        let db = &*FONTDB;
        // 맑은 고딕 파일도 한 번 열어 디스크 캐시에 올린다
        let _ = crate::measure::text_width("가", 10.0, false, 0.0);
        log::info!("글꼴 {}개 미리 읽음 ({:.1}초)", db.len(), t0.elapsed().as_secs_f32());
    }).ok();
}

/// CSS `local("이름")` 이 가리키는 글꼴 파일: '전체 이름'(name 표 4번)이나 PostScript 이름(6번)이 같은 것 (빈칸·대소문자 무시).
/// 보통 그 글꼴의 보통 굵기 파일이다 ('Malgun Gothic' → malgun.ttf, 굵은 것은 'Malgun Gothic Bold'). 없으면 None
pub fn font_local(name: &str) -> Option<(Vec<u8>, u32)> {
    let db = &*FONTDB;
    let squash = |s: &str| s.to_lowercase().replace(' ', "");
    let want = squash(name);
    let mut out = None;
    // 그 이름의 글꼴 가족에 든 파일만 본다 (전체 이름은 가족 이름으로 시작한다)
    for f in db.faces() {
        if out.is_some() {
            break;
        }
        let related = squash(&f.post_script_name) == want || f.families.iter().any(|(n, _)| want.starts_with(&squash(n)));
        if !related {
            continue;
        }
        db.with_face_data(f.id, |data, index| {
            if squash(&f.post_script_name) == want || full_names(data, index).iter().any(|n| squash(n) == want) {
                out = Some((data.to_vec(), index));
            }
        });
    }
    out
}

/// 글꼴 파일의 '전체 이름'들 (name 표 nameID 4 — 언어별로 여럿)
fn full_names(data: &[u8], index: u32) -> Vec<String> {
    let u16at = |o: usize| data.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    let u32at = |o: usize| data.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let mut out = vec![];
    let run = || -> Option<()> {
        let base = if data.get(0..4)? == b"ttcf" { u32at(12 + 4 * index as usize)? } else { 0 };
        let n = u16at(base + 4)?;
        let mut name = None;
        for i in 0..n {
            let rec = base + 12 + 16 * i;
            if data.get(rec..rec + 4)? == b"name" {
                name = Some(u32at(rec + 8)?);
            }
        }
        let name = name?;
        let count = u16at(name + 2)?;
        let strings = name + u16at(name + 4)?;
        for i in 0..count {
            let r = name + 6 + 12 * i;
            let (platform, name_id, len, off) = (u16at(r)?, u16at(r + 6)?, u16at(r + 8)?, u16at(r + 10)?);
            if name_id != 4 {
                continue;
            }
            let raw = data.get(strings + off..strings + off + len)?;
            let s = if platform == 3 || platform == 0 {
                String::from_utf16_lossy(&raw.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<u16>>())
            } else {
                raw.iter().map(|b| *b as char).collect()
            };
            if !s.is_empty() {
                out.push(s);
            }
        }
        Some(())
    };
    let mut run = run;
    let _ = run();
    out
}

/// 글꼴 이름·굵기에 가장 가까운 시스템 글꼴 파일 (CSS 글꼴 고르기처럼 굵기는 가까운 것으로). 없는 글꼴이면 None — measure.rs 가 템플릿 글꼴 폭을 잴 때
pub fn font_face(family: &str, weight: u16) -> Option<(Vec<u8>, u32)> {
    use resvg::usvg::fontdb::{Family, Query, Weight};
    let db = &*FONTDB;
    let q = |name: &str| db.query(&Query { families: &[Family::Name(name)], weight: Weight(weight), ..Default::default() });
    let squash = |s: &str| s.to_lowercase().replace(' ', "");
    let id = q(family).or_else(|| {
        // 글꼴 이름은 대소문자·빈칸을 가리지 않는다 (render.js localFontAlias 도 빈칸 없는 이름을 같이 찾는다)
        let want = squash(family);
        let real = db.faces().find_map(|f| f.families.iter().find(|(n, _)| squash(n) == want).map(|(n, _)| n.clone()))?;
        q(&real)
    })?;
    let mut out = None;
    db.with_face_data(id, |data, index| out = Some((data.to_vec(), index)));
    out
}

/// 시스템 글꼴 하나의 파일 내용 (조작 화면 egui 가 PPT 글꼴로 그릴 때). 이름은 '구세군체 Bold' 처럼 전체 이름도 받는다
pub fn font_bytes(name: &str) -> Option<(Vec<u8>, u32)> {
    use resvg::usvg::fontdb::{Family, Query, Weight};
    let db = &*FONTDB;
    let want = name.trim();
    let bold = want.to_lowercase().ends_with(" bold");
    let base = if bold { want.get(..want.len().saturating_sub(5)).unwrap_or(want).trim() } else { want }; // 글자 경계가 아닐 수 있다
    let id = db
        .faces()
        .find(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(want)) || f.post_script_name.eq_ignore_ascii_case(&want.replace(' ', "")))
        .map(|f| f.id)
        .or_else(|| db.query(&Query { families: &[Family::Name(base)], weight: if bold { Weight::BOLD } else { Weight::NORMAL }, ..Default::default() }))?;
    let mut out = None;
    db.with_face_data(id, |data, index| out = Some((data.to_vec(), index)));
    out
}

/// 글꼴 파일을 메모리에 복사하지 않고 파일 매핑으로 연다 (프로그램 끝까지 유지, 경로별 한 번).
/// 한글 글꼴은 파일 하나가 10~30MB 라, 복사하면 PPT 에 쓰인 글꼴 수만큼 전용 메모리가 늘었다.
pub fn map_font_file(path: &Path) -> Option<&'static [u8]> {
    type Shared = Arc<dyn AsRef<[u8]> + Send + Sync>;
    static MAPS: Lazy<parking_lot::Mutex<std::collections::HashMap<std::path::PathBuf, Option<&'static [u8]>>>> = Lazy::new(Default::default);
    let mut maps = MAPS.lock();
    if let Some(v) = maps.get(path) {
        return *v;
    }
    let v = (|| {
        let mut tmp = resvg::usvg::fontdb::Database::new();
        tmp.load_font_file(path).ok()?;
        let id = tmp.faces().next()?.id;
        // 안전: 시스템 글꼴 파일은 프로그램이 도는 동안 바뀌지 않는다고 본다 (fontdb 도 같은 가정으로 매핑한다)
        let (data, _) = unsafe { tmp.make_shared_face_data(id)? };
        let keep: &'static Shared = Box::leak(Box::new(data));
        let bytes: &'static [u8] = (**keep).as_ref();
        Some(bytes)
    })();
    maps.insert(path.to_path_buf(), v);
    v
}

/// font_bytes 와 같지만 복사하지 않는다 (파일 매핑). 파일이 아닌 글꼴이면 None
pub fn font_static(name: &str) -> Option<(&'static [u8], u32)> {
    use resvg::usvg::fontdb::{Family, Query, Source, Weight};
    let db = &*FONTDB;
    let want = name.trim();
    let bold = want.to_lowercase().ends_with(" bold");
    let base = if bold { want.get(..want.len().saturating_sub(5)).unwrap_or(want).trim() } else { want };
    let id = db
        .faces()
        .find(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(want)) || f.post_script_name.eq_ignore_ascii_case(&want.replace(' ', "")))
        .map(|f| f.id)
        .or_else(|| db.query(&Query { families: &[Family::Name(base)], weight: if bold { Weight::BOLD } else { Weight::NORMAL }, ..Default::default() }))?;
    let (src, index) = db.face_source(id)?;
    let path = match src {
        Source::File(p) => p,
        Source::SharedFile(p, _) => p,
        Source::Binary(_) => return None,
    };
    Some((map_font_file(&path)?, index))
}

/// SVG 글 → PNG (가로 width px). 그림 href 는 dir 기준으로 읽는다
pub fn render_png(svg: &str, dir: &Path, width: u32) -> Result<Vec<u8>, String> {
    let mut opt = resvg::usvg::Options { resources_dir: Some(dir.to_path_buf()), ..Default::default() };
    opt.fontdb = FONTDB.clone();
    let tree = resvg::usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())?;
    let sz = tree.size();
    let scale = width as f32 / sz.width().max(1.0);
    let h = (sz.height() * scale).round().max(1.0) as u32;
    let mut pm = resvg::tiny_skia::Pixmap::new(width, h).ok_or("그림 크기 오류")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pm.as_mut());
    pm.encode_png().map_err(|e| e.to_string())
}

/// 직접 그린 캐시의 판. 그리는 방식이 바뀌면 올린다 (예전 캐시를 다시 만들게)
/// rs2: 그림 효과(duotone 등) · 줄 간격 넓힌 글의 자리 · PPT 글꼴로 폭 재기
pub const CACHE_TAG: &str = "pptx-rs2";

/// 파일 → 캐시 폴더에 그림·요소를 만들고 meta 를 돌려준다
pub fn build_cache(data_dir: &Path, file: &str) -> Result<Value, String> {
    let key = crate::hymns::cache_key(file, crate::pptx::build::CACHE_TAG);
    let dir = data_dir.join("hymn-cache").join(&key);
    if let Ok(t) = std::fs::read_to_string(dir.join("meta.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&t) {
            return Ok(v);
        }
    }
    let bytes = std::fs::read(file).map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let r = build_into(&bytes, &dir)?;
    let (number, title, name) = crate::hymns::parse_name(Path::new(file));
    let url = |f: &str| format!("/hymn/{key}/{f}");
    let meta = json!({
        "key": key, "number": number, "title": title, "name": name, "file": file, "mode": "pptx", "background": null, "scores": [], "texts": [],
        "slides": r.slides.iter().map(|f| url(f)).collect::<Vec<_>>(), "slideTexts": r.texts, "aspect": r.w / r.h, "layers": true,
    });
    std::fs::write(dir.join("meta.json"), meta.to_string()).map_err(|e| e.to_string())?;
    Ok(meta)
}

/// [웹판] 파일 없이: pptx 바이트 → 슬라이드마다 (그림을 data: 로 넣은 SVG, 슬라이드 글). 그리는 규칙은 build_into 의 slide-NNN.svg 와 같다.
/// 브라우저가 이 SVG 를 그 PC 글꼴로 canvas 에 그려 PNG 로 만든다 (web/app/media-glue.js pptToSlideshow). docs/web/pptx-web.md
pub struct SvgDeck {
    pub w: f64,
    pub h: f64,
    pub slides: Vec<(String, String)>,
}

pub fn slide_svgs(bytes: &[u8]) -> Result<SvgDeck, String> {
    let mut doc = Doc::open(bytes)?;
    if doc.slides.is_empty() {
        return Err(crate::i18n::tr("슬라이드가 없는 파일입니다.").into());
    }
    let mut uris: HashMap<String, String> = HashMap::new();
    let mut out = vec![];
    for k in 0..doc.slides.len() {
        let slide = match doc.slide(k) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("슬라이드 {} 를 읽지 못함: {e}", k + 1);
                continue;
            }
        };
        let mut parts: Vec<String> = vec![];
        let mut add = |f: &Option<Fill>| {
            if let Some(Fill::Blip { part: Some(p), .. }) = f {
                parts.push(p.clone());
            }
        };
        add(&Some(slide.bg.clone()));
        for sh in &slide.shapes {
            add(&sh.fill);
            add(&sh.pic);
        }
        for p in parts {
            if uris.contains_key(&p) || !ok_ext(&ext_of(&p)) {
                continue;
            }
            let (base, fx) = match p.split_once("#fx:") {
                Some((b, f)) => (b.to_string(), Some(f.to_string())),
                None => (p.clone(), None),
            };
            if let Some(b) = doc.pkg.raw(&base) {
                let done = fx.as_deref().and_then(|f| apply_fx(b, f));
                let mime = if done.is_some() {
                    "image/png".to_string()
                } else {
                    match ext_of(&base).as_str() {
                        "jpg" | "jpeg" => "image/jpeg".into(),
                        "svg" => "image/svg+xml".into(),
                        e => format!("image/{e}"),
                    }
                };
                uris.insert(p, format!("data:{mime};base64,{}", crate::hymns::b64(done.as_deref().unwrap_or(b))));
            }
        }
        let embed = |p: &str| uris.get(p).cloned();
        out.push((slide_svg(&slide, &embed, &|_| false), slide_text(&slide)));
    }
    if out.is_empty() {
        return Err(crate::i18n::tr("슬라이드를 그리지 못했습니다.").into());
    }
    Ok(SvgDeck { w: doc.w, h: doc.h, slides: out })
}

pub struct Built {
    pub w: f64,
    pub h: f64,
    pub slides: Vec<String>,
    pub texts: Vec<String>,
}

/// 실제 일: pptx 바이트 → dir 에 파일들
pub fn build_into(bytes: &[u8], dir: &Path) -> Result<Built, String> {
    let mut doc = Doc::open(bytes)?;
    if doc.slides.is_empty() {
        return Err(crate::i18n::tr("슬라이드가 없는 파일입니다.").into());
    }
    // 그림 복사 (같은 그림은 한 번)
    let mut names: HashMap<String, String> = HashMap::new();
    let mut slides_out = vec![];
    let mut texts = vec![];
    let mut bgs = vec![];
    let mut recs_all = vec![];
    for k in 0..doc.slides.len() {
        let slide = match doc.slide(k) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("슬라이드 {} 를 읽지 못함: {e}", k + 1);
                continue;
            }
        };
        // 이 슬라이드가 쓰는 그림을 먼저 캐시에
        let mut parts: Vec<String> = vec![];
        let mut add = |f: &Option<Fill>| {
            if let Some(Fill::Blip { part: Some(p), .. }) = f {
                parts.push(p.clone());
            }
        };
        add(&Some(slide.bg.clone()));
        for sh in &slide.shapes {
            add(&sh.fill);
            add(&sh.pic);
        }
        for p in parts {
            if names.contains_key(&p) || !ok_ext(&ext_of(&p)) {
                continue;
            }
            // '파트#fx:효과' 면 효과를 칠한 PNG 를 따로 둔다 (같은 그림을 효과 없이 쓴 곳과 섞이지 않게 이름을 통째로 열쇠로)
            let (base, fx) = match p.split_once("#fx:") {
                Some((b, f)) => (b.to_string(), Some(f.to_string())),
                None => (p.clone(), None),
            };
            if let Some(b) = doc.pkg.raw(&base) {
                let e = ext_of(&base);
                let done = fx.as_deref().and_then(|f| apply_fx(b, f));
                let name = format!("media-{}.{}", names.len() + 1, if done.is_some() { "png".into() } else if e == "jpeg" { "jpg".into() } else { e });
                let _ = std::fs::write(dir.join(&name), done.as_deref().unwrap_or(b));
                names.insert(p, name);
            }
        }
        let embed = |p: &str| names.get(p).cloned();
        let has = |p: &str| names.contains_key(p);
        let tag = format!("{:03}", k + 1);
        let mut recs = vec![];
        let mut skip = vec![false; slide.shapes.len()];
        let mut m = 0;
        for (i, sh) in slide.shapes.iter().enumerate() {
            let how = classify(sh, &has);
            if how == "bg" {
                continue;
            }
            skip[i] = true;
            if how == "skip" {
                continue;
            }
            let bx = (r2(sh.x), r2(sh.y), r2(sh.w), r2(sh.h));
            let body = match how {
                "pic" => {
                    let Some(Fill::Blip { part, crop, alpha }) = &sh.pic else { unreachable!() };
                    let mut v = json!({ "kind": "image", "id": sh.id, "l": bx.0, "t": bx.1, "w": bx.2, "h": bx.3, "file": part.as_deref().and_then(embed), "fit": "cover", "opacity": alpha });
                    if let Some(c) = crop {
                        v["crop"] = json!({ "l": c[0], "t": c[1], "r": c[2], "b": c[3] });
                    }
                    Some(v)
                }
                "shape" => {
                    let Some(Fill::Solid(c)) = &sh.fill else { unreachable!() };
                    let ss = sh.w.min(sh.h);
                    Some(json!({ "kind": "shape", "id": sh.id, "l": bx.0, "t": bx.1, "w": bx.2, "h": bx.3, "fill": c.hex(), "ellipse": sh.prst == "ellipse" || sh.prst == "flowChartConnector", "radius": if sh.prst == "roundRect" { r2(ss * sh.adj / 100000.0) } else { 0.0 }, "opacity": c.a }))
                }
                "element" => element_svg(sh, &embed).map(|svg| {
                    m += 1;
                    let f = format!("slide-{tag}-e{m:02}.svg");
                    let _ = std::fs::write(dir.join(&f), svg);
                    let pad = sh.line.as_ref().map(|l| l.w).unwrap_or(0.0) + 1.0;
                    json!({ "kind": "image", "id": sh.id, "l": r2(sh.x - pad), "t": r2(sh.y - pad), "w": r2(sh.w + 2.0 * pad), "h": r2(sh.h + 2.0 * pad), "file": f, "fit": "contain", "opacity": 1 })
                }),
                _ => None,
            };
            let tr = if sh.text.as_ref().is_some_and(|t| t.has_text) { text_record(sh) } else { None };
            if let Some(b) = body {
                recs.push(b);
            }
            if let Some(t) = tr {
                recs.push(t);
            }
        }
        let full = slide_svg(&slide, &embed, &|_| false);
        let bg = slide_svg(&slide, &embed, &|i| skip[i]);
        let f_full = format!("slide-{tag}.svg");
        let f_bg = format!("slide-{tag}-bg.svg");
        std::fs::write(dir.join(&f_full), &full).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(&f_bg), &bg).map_err(|e| e.to_string())?;
        // PNG (조작 화면 미리보기 · 출력 화면): 1920 폭
        let png = format!("slide-{tag}.png");
        match render_png(&full, dir, 1920) {
            Ok(b) => {
                let _ = std::fs::write(dir.join(&png), b);
                slides_out.push(png);
            }
            Err(e) => {
                log::warn!("PNG 를 만들지 못해 SVG 로: {e}");
                slides_out.push(f_full.clone());
            }
        }
        let bg_png = format!("slide-{tag}-bg.png");
        bgs.push(match render_png(&bg, dir, 1920) {
            Ok(b) => {
                let _ = std::fs::write(dir.join(&bg_png), b);
                bg_png
            }
            Err(_) => f_bg,
        });
        texts.push(slide_text(&slide));
        recs_all.push(recs);
    }
    if slides_out.is_empty() {
        return Err(crate::i18n::tr("슬라이드를 그리지 못했습니다.").into());
    }
    // [트랙 A] PowerPoint 로 배경 그림을 만들 때 숨길 도형 id (보이는 슬라이드 번호 → cNvPr id)
    let mut hide = serde_json::Map::new();
    for (k, recs) in recs_all.iter().enumerate() {
        let mut ids: Vec<String> = recs.iter().filter_map(|r| r["id"].as_str().filter(|s| !s.is_empty()).map(String::from)).collect();
        ids.dedup();
        if !ids.is_empty() {
            hide.insert((k + 1).to_string(), json!(ids));
        }
    }
    let layers = json!({ "v": 4, "w": doc.w, "h": doc.h, "engine": "rs", "bgs": bgs, "slides": recs_all, "hide": hide, "texts": texts });
    std::fs::write(dir.join("layers.json"), layers.to_string()).map_err(|e| e.to_string())?;
    Ok(Built { w: doc.w, h: doc.h, slides: slides_out, texts })
}

#[cfg(test)]
mod tests {
    /// 실제 파일 여러 개 (설치판 길 = 웹과 같은 slide_svgs): WP_PPTX_LIST=<경로 JSON 배열 파일> cargo test -p wp-core real_pptx_list -- --ignored --nocapture
    /// 파일마다 번호 · 크기 · 그린 슬라이드 / presentation.xml 의 슬라이드 수 · 걸린 시간 (파일 이름은 찍지 않음)
    #[test]
    #[ignore]
    fn real_pptx_list() {
        let list: Vec<String> = serde_json::from_str(&std::fs::read_to_string(std::env::var("WP_PPTX_LIST").unwrap()).unwrap()).unwrap();
        let (mut ok, mut bad) = (0, 0);
        for (i, f) in list.iter().enumerate() {
            let bytes = std::fs::read(f).unwrap();
            let want = super::Doc::open(&bytes).map(|d| d.slides.len()).unwrap_or(0);
            let t0 = web_time::Instant::now();
            match super::slide_svgs(&bytes) {
                Ok(d) => {
                    let all = d.slides.len() == want;
                    if all { ok += 1 } else { bad += 1 }
                    eprintln!("{i}: {}MB · 슬라이드 {}/{want} · SVG {}MB · {:?}{}", bytes.len() >> 20, d.slides.len(), d.slides.iter().map(|s| s.0.len()).sum::<usize>() >> 20, t0.elapsed(), if all { "" } else { " ← 모자람" });
                }
                Err(e) => {
                    bad += 1;
                    eprintln!("{i}: {}MB · 실패: {e}", bytes.len() >> 20);
                }
            }
        }
        eprintln!("다 나옴 {ok} · 모자람/실패 {bad}");
        assert_eq!(bad, 0);
    }

    /// 실제 파일로: WP_PPTX=<파일> WP_OUT=<폴더> cargo test -p wp-core real_pptx -- --ignored
    #[test]
    #[ignore]
    fn real_pptx() {
        let f = std::env::var("WP_PPTX").unwrap();
        let out = std::path::PathBuf::from(std::env::var("WP_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let t0 = web_time::Instant::now();
        let r = super::build_into(&std::fs::read(&f).unwrap(), &out).unwrap();
        eprintln!("슬라이드 {}장 {:?} ({}x{}pt)", r.slides.len(), t0.elapsed(), r.w, r.h);
        for t in r.texts.iter().take(3) { eprintln!("글: {}", t.chars().take(80).collect::<String>()); }
    }
}

#[cfg(test)]
mod web_svg_tests {
    /// [웹판] slide_svgs 는 build_into 의 slide-NNN.svg 와 같은 그림 (그림 href 만 파일 이름 대신 data:)
    #[test]
    fn slide_svgs_match_build_into() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(16, 9, image::Rgba([0, 128, 255, 255]))).write_to(&mut png, image::ImageFormat::Png).unwrap();
        use crate::pptxout::Out;
        let slides = [
            Out::Text { body: "어둠이 걷히고 아침이 오네
새 빛 비추시는 주님을 보네".into(), caption: "아침 빛".into(), title: false },
            Out::Text { body: "주일 예배".into(), caption: "견본 교회".into(), title: true },
            Out::Image { bytes: png.into_inner(), ext: "png", bg: "000000".into(), w: 16, h: 9 },
        ];
        let deck = crate::pptxout::write_pptx(&slides, "시험").unwrap();
        let d = super::slide_svgs(&deck).unwrap();
        let dir = std::env::temp_dir().join(format!("wp-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let b = super::build_into(&deck, &dir).unwrap();
        assert_eq!(d.slides.len(), b.slides.len());
        for (k, (svg, text)) in d.slides.iter().enumerate() {
            let file = std::fs::read_to_string(dir.join(format!("slide-{:03}.svg", k + 1))).unwrap();
            let strip = |s: &str| s.split("href=\"").map(|x| x.split_once('"').map(|(_, r)| r).unwrap_or(x)).collect::<Vec<_>>().join("");
            assert_eq!(strip(svg), strip(&file), "슬라이드 {}", k + 1);
            assert_eq!(text, &b.texts[k]);
            assert!(!svg.contains("href=\"media-"), "그림은 data: 로");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod fx_tests {
    fn png(px: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(2, 1, image::Rgba(px));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn first(b: &[u8]) -> [u8; 4] {
        image::load_from_memory(b).unwrap().to_rgba8().get_pixel(0, 0).0
    }
    #[test]
    fn picture_effects_recolor() {
        // duotone: 검정 → 첫 색, 흰색 → 둘째 색, 투명도는 그대로
        assert_eq!(first(&super::apply_fx(&png([0, 0, 0, 200]), "duo=1f3a8a,fbf8f1").unwrap()), [0x1f, 0x3a, 0x8a, 200]);
        assert_eq!(first(&super::apply_fx(&png([255, 255, 255, 255]), "duo=1f3a8a,fbf8f1").unwrap()), [0xfb, 0xf8, 0xf1, 255]);
        // 회색: 빨강이 회색으로
        let g = first(&super::apply_fx(&png([255, 0, 0, 255]), "gray").unwrap());
        assert!(g[0] == g[1] && g[1] == g[2] && g[0] > 40 && g[0] < 70, "{g:?}");
        // 흑백
        assert_eq!(first(&super::apply_fx(&png([200, 200, 200, 255]), "bi=0.5000").unwrap())[0], 255);
        // 한 색을 투명으로
        assert_eq!(first(&super::apply_fx(&png([255, 255, 255, 255]), "chg=ffffff,ffffff,0.000").unwrap())[3], 0);
        // 그림이 아니면 None (원본 그대로 쓴다)
        assert!(super::apply_fx(b"<svg/>", "gray").is_none());
        assert_eq!(super::ext_of("ppt/media/image1.JPEG#fx:duo=1f3a8a,fbf8f1"), "jpeg");
    }
}
