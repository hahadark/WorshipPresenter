// 설치판 자동 따라가기: 곡 이름 · 부분 표시 → 중계 큐 자리 {m, s, x}
// F:\aside\newyear2027-praise worker/follow.js (2027 신년축복성회 중계 큐, 같은 저작자) 를 그대로 옮겼다 — 고칠 때 두 곳을 같이 본다.
// 교회별 중계 큐는 걸어 둔 큐시트 하나라 meetings 는 [그 큐시트] 하나, m 은 늘 0 이다.

/** 곡 이름 비교용: 앞 번호(새찬송가 268장 · 1.)·띄어쓰기·문장부호 빼기, dropParen 이면 괄호 안 글도 뺌 */
export function normTitle(s, dropParen = false) {
  let t = String(s ?? "").normalize("NFC").trim();
  t = t.replace(/^(?:(?:새|통일)?\s*찬송가\s*)?\d{1,4}\s*(?:장|번)?\s*(?:[.:)\]-]\s*)?(?=\S)/, "");
  if (dropParen) t = t.replace(/\([^)]*\)|\[[^\]]*\]|（[^）]*）|<[^>]*>/g, "");
  return t.toLowerCase().replace(/[\s()[\]{}（）<>'"“”‘’`.,!?~·•:;\-_/\\|…]/g, "");
}

/** 부분 이름 → 비교 기호: v1 · v(번호 없는 절) · c · c2 · b · pc · i · int · e · t · q:글(가사 일부 반복) · ""(모름) */
export function normLabel(s) {
  let t = String(s ?? "").normalize("NFC").trim().toLowerCase().replace(/[\s"'“”‘’[\](){}]/g, "");
  t = t.replace(/(?:-\d+)+$/, ""); // 둘째 장 이름표(Chorus-2) · 설치판이 화면에 맞춰 나눈 꼬리(-1 · -2), 겹쳐도(Chorus-2-1) 뗀다
  if (!t) return "";
  let m;
  if ((m = t.match(/^(?:v|verse|절)(\d*)$/))) return "v" + m[1];
  if ((m = t.match(/^(\d+)절$/))) return "v" + m[1];
  if ((m = t.match(/^(\d+)$/))) return "v" + m[1];
  if ((m = t.match(/^(?:c|ch|chorus|refrain|후렴|후|코러스)(\d*)$/))) return "c" + m[1];
  if ((m = t.match(/^(?:b|br|bridge|브릿지|브리지)(\d*)$/))) return "b" + m[1];
  if ((m = t.match(/^(?:pc|pre|prechorus|pre-chorus|프리코러스|프리)(\d*)$/))) return "pc" + m[1];
  if (/^(?:i|in|intro|인트로|전주)$/.test(t)) return "i";
  if (/^(?:int|inst|interlude|간주)$/.test(t)) return "int";
  if (/^(?:e|end|ending|outro|엔딩|아웃트로|마무리|후주)$/.test(t)) return "e";
  if (/^(?:t|tag|태그)$/.test(t)) return "t";
  if (/^(?:대기|곡전체)$/.test(t)) return "";
  // 설명이 붙은 큐시트 칸: "[내 평생에] 후렴으로 시작" = 후렴
  if (/후렴/.test(t)) return "c";
  if (/브릿지|브리지/.test(t)) return "b";
  return "q:" + t.replace(/[.,!?~·…]/g, "");
}

/** 두 부분 기호가 같은 부분인가 (V ↔ V1, C ↔ C1, 태그 ↔ 가사 반복) */
export function labelEq(a, b) {
  if (!a || !b) return false;
  if (a === b) return true;
  const fam = (x) => x.replace(/\d+$/, "");
  const loose = ["v", "c", "b", "pc"];
  if (fam(a) === fam(b) && loose.includes(fam(a)) && (a === fam(a) || b === fam(b))) return true;
  if ((a === "t" && b.startsWith("q:")) || (b === "t" && a.startsWith("q:"))) return true;
  if (a.startsWith("q:") && b.startsWith("q:")) {
    const x = a.slice(2), y = b.slice(2);
    return Math.min(x.length, y.length) >= 3 && (x.includes(y) || y.includes(x));
  }
  return false;
}

function songKeys(song) {
  const names = [song.title, song.score, ...(song.aliases || [])].filter(Boolean);
  const keys = new Set();
  for (const n of names) for (const d of [false, true]) { const k = normTitle(n, d); if (k) keys.add(k); }
  return keys;
}

/** 곡 하나가 신호 이름과 얼마나 맞나: 3 같음 · 2 한쪽이 다른 쪽을 품음(4글자 이상) · 0 아님 */
export function titleScore(song, title) {
  const want = [normTitle(title, false), normTitle(title, true)].filter(Boolean);
  if (!want.length) return 0;
  const keys = songKeys(song);
  if (want.some((w) => keys.has(w))) return 3;
  for (const w of want) for (const k of keys) {
    if (Math.min(w.length, k.length) >= 4 && (w.includes(k) || k.includes(w))) return 2;
  }
  return 0;
}

/** 2027년 1월 4일 (월) → "2027-01-04" */
function ymd(d) {
  const m = String(d || "").match(/(\d{4})\D+(\d{1,2})\D+(\d{1,2})/);
  return m ? `${m[1]}-${m[2].padStart(2, "0")}-${m[3].padStart(2, "0")}` : "";
}
export function todayKST(now = Date.now()) {
  return new Date(now + 9 * 3600_000).toISOString().slice(0, 10);
}

/** 곡 찾기: 지금 집회 안에서 먼저(지금 곡 → 뒤쪽 가까운 곡 → 앞쪽), 없으면 오늘 날짜의 다른 집회 */
export function findSong(data, pos, title, today = todayKST()) {
  const order = [pos.m, ...data.meetings.map((_, i) => i).filter((i) => i !== pos.m && ymd(data.meetings[i].date) === today)];
  for (const m of order) {
    let best = null;
    data.meetings[m].songs.forEach((song, s) => {
      if (song.kind === "pre") return;
      const sc = titleScore(song, title);
      if (!sc) return;
      const d = m === pos.m ? s - pos.s : s;
      const dist = d >= 0 ? d : 1000 - d; // 뒤쪽(앞으로 부를 곡)을 먼저
      if (!best || sc > best.sc || (sc === best.sc && dist < best.dist)) best = { m, s, sc, dist };
    });
    if (best) return { m: best.m, s: best.s, how: best.sc === 3 ? "title" : "title-part" };
  }
  return null;
}

/** 가장 긴 공통 부분열로 설치판 부분 차례(P) ↔ 큐시트 칸을 반복만큼 늘린 차례(E) 짝짓기 → P 의 각 자리에 맞는 E 자리(없으면 -1) */
function align(P, E) {
  const n = P.length, m = E.length;
  const L = Array.from({ length: n + 1 }, () => new Int16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) {
    L[i][j] = labelEq(P[i], E[j]) ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
  }
  const out = new Array(n).fill(-1);
  let i = 0, j = 0;
  while (i < n && j < m) {
    if (labelEq(P[i], E[j]) && L[i][j] === L[i + 1][j + 1] + 1) { out[i] = j; i++; j++; }
    else if (L[i + 1][j] >= L[i][j + 1]) i++;
    else j++;
  }
  return out;
}

/**
 * 곡 안의 칸 찾기. curX: 이미 이 곡에 있으면 지금 칸(아니면 -1). prev: 같은 곡의 앞 신호(방향 판단).
 * 반복(C×3)은 한 칸이라 같은 칸에 머문다. 못 찾으면 null.
 */
export function findSection(song, sig, curX = -1, prev = null) {
  const secs = song.sections || [];
  if (secs.length < 2) return { x: 0, how: "whole" };
  const L = normLabel(sig.label);
  if (!L) return null;
  // 1) 부를 순서 전체를 맞대어 본다 (설치판이 보낸 parts · part)
  const P = Array.isArray(sig.parts) ? sig.parts.map(normLabel) : [];
  const k = Number.isInteger(sig.part) ? sig.part : -1;
  if (k >= 0 && k < P.length && labelEq(P[k], L) && P.length <= 400) {
    const E = [];
    secs.forEach((sec, x) => { for (let r = 0; r < Math.min(sec.reps || 1, 20); r++) E.push({ x, l: normLabel(sec.label) }); });
    const a = align(P, E.map((e) => e.l));
    if (a[k] >= 0) return { x: E[a[k]].x, how: "order" };
  }
  // 2) 이름만으로: 지금 칸이 맞으면 머묾, 아니면 넘긴 방향으로 가장 가까운 칸
  const cands = secs.map((sec, x) => (labelEq(normLabel(sec.label), L) ? x : -1)).filter((x) => x >= 0);
  if (!cands.length) return null;
  if (curX >= 0 && cands.includes(curX)) return { x: curX, how: "stay" };
  const back = prev && Number.isInteger(prev.index) && Number.isInteger(sig.index) && sig.index < prev.index;
  if (curX >= 0) {
    const c = back ? [...cands].reverse().find((x) => x < curX) : cands.find((x) => x > curX);
    if (c !== undefined) return { x: c, how: "label" };
  }
  return { x: back && curX >= 0 ? cands[cands.length - 1] : cands[0], how: "label" };
}

/**
 * 신호 하나 → 결과 {result, pos?, how}
 * result: probe(연결 시험) · skip(곡 아님) · nomatch(없는 곡) · applied(곡·칸) · song(곡만, 칸 그대로/처음) · same(이미 그 자리)
 */
export function matchSignal(data, pos, sig, prev = null, today) {
  if (!sig || sig.probe || !String(sig.title || "").trim()) return { result: "probe" };
  if (sig.itemType === "bible" || sig.itemType === "audio") return { result: "skip" };
  const hit = findSong(data, pos, sig.title, today);
  if (!hit) return { result: "nomatch" };
  const song = data.meetings[hit.m].songs[hit.s];
  const same = hit.m === pos.m && hit.s === pos.s;
  const prevSame = prev && prev.title === sig.title ? prev : null;
  const sec = findSection(song, sig, same ? pos.x : -1, prevSame);
  const target = { m: hit.m, s: hit.s, x: sec ? sec.x : same ? pos.x : 0 };
  const result = same && target.x === pos.x ? "same" : sec ? "applied" : "song";
  return { result, pos: target, how: `${hit.how}/${sec ? sec.how : "none"}` };
}
