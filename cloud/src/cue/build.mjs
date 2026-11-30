// 교회 큐시트 문서 → 중계 큐 자료 (신년성회 public/data.json 의 meetings[] 한 칸과 같은 모양 — follow.mjs · 화면이 그대로 쓴다)
// 곡(찬양)은 '부를 순서'(order)를 부분 칸으로 펼치고, 같은 부분이 이어지면 반복(×N) 한 칸으로 묶는다.
// 이름표 없는 찬송가 · PPT 는 설치판 '부분 표시'(partMarks)를, 그것도 없으면 곡 한 칸. 성경 · 공지 같은 순서도 목록에 한 칸으로 넣는다.
//
// 중계 큐 칸을 사람(또는 나중에 AI 챗봇)이 직접 정하려면 큐시트 순서에 `cue` 를 넣는다 — 있으면 위 규칙보다 먼저 쓴다 (docs/web/church-cue.md '큐시트 순서의 cue'):
//   item.cue = { sections: [{ label:'V1', hint:'1절', reps:2, note:'목소리만', tone:'arr'|'pray'|'fin'|'link' }], start:'건반', end:'합심기도', endTone:'pray', memo:'…', key:'A' }
// 신년성회 data.json 의 곡 한 칸과 같은 모양이라 그쪽 자료(cuesheet.py → make_data.py)도 이 칸으로 옮겨 넣을 수 있다.

/** 가사의 이름표 줄 [V1] [후렴] (대괄호 안 A~G 한 글자 · 기타 코드는 이름표가 아님 — 설치판 slides.rs is_label 과 같게) */
const LABEL_RE = /^\s*\[([^\]\n]{1,24})\]\s*$/;
const CHORD_RE = /^[A-G](?:#|b)?(?:m|maj|min|sus|dim|aug|add)?\d*(?:\/[A-G](?:#|b)?)?$/;
export function lyricLabels(lyrics) {
  const out = [];
  for (const block of String(lyrics || '').replace(/\r/g, '').split(/\n\s*\n/)) {
    let label = '', text = false;
    for (const line of block.split('\n')) {
      const m = LABEL_RE.exec(line);
      if (m && !CHORD_RE.test(m[1].trim())) label = m[1].trim();
      else if (line.trim()) text = true;
    }
    if (text && label) out.push(label);
  }
  return out;
}

/** 부분 이름 → 보일 짧은 이름 · 풀이 (1절 → V1 · 1절, 후렴 → C · 후렴) */
export function sectionName(raw) {
  const t = String(raw || '').trim();
  const k = t.toLowerCase().replace(/[\s"'“”‘’[\](){}]/g, '').replace(/(?:-\d+)+$/, '');
  let m;
  if ((m = k.match(/^(?:v|verse|절)(\d*)$/)) || (m = k.match(/^(\d+)절$/)) || (m = k.match(/^(\d+)$/))) return { label: `V${m[1] || ''}`, hint: m[1] ? `${m[1]}절` : '절' };
  if ((m = k.match(/^(?:c|ch|chorus|refrain|후렴|후|코러스)(\d*)$/))) return { label: `C${m[1] || ''}`, hint: m[1] ? `후렴 ${m[1]}` : '후렴' };
  if ((m = k.match(/^(?:b|br|bridge|브릿지|브리지)(\d*)$/))) return { label: `B${m[1] || ''}`, hint: '브릿지' };
  if ((m = k.match(/^(?:pc|pre|prechorus|pre-chorus|프리코러스|프리)(\d*)$/))) return { label: `PC${m[1] || ''}`, hint: '프리코러스' };
  if (/^(?:i|in|intro|인트로|전주)$/.test(k)) return { label: '전주', hint: '' };
  if (/^(?:int|inst|interlude|간주)$/.test(k)) return { label: '간주', hint: '' };
  if (/^(?:e|end|ending|outro|엔딩|아웃트로|마무리|후주)$/.test(k)) return { label: '엔딩', hint: '' };
  if (/^(?:t|tag|태그)$/.test(k)) return { label: 'Tag', hint: '태그' };
  return { label: t.slice(0, 24), hint: '' };
}

/**
 * 부분 이름 목록 → 칸 [{label, hint, reps?}]. 부를 순서(repeat)는 이어지는 같은 부분이 반복이라 ×N 한 칸,
 * 슬라이드마다의 '부분 표시'(repeat=false)는 같은 부분의 여러 장이라 그냥 한 칸 (설치판 신호의 parts 와 같은 셈)
 */
export function sectionsOf(names, repeat = true) {
  const out = [];
  for (const raw of names) {
    const n = sectionName(raw);
    if (!n.label || n.label === '-' || n.label === '_') continue;
    const last = out[out.length - 1];
    if (last && last.label === n.label) { if (repeat) last.reps = (last.reps || 1) + 1; continue; }
    out.push({ ...n });
  }
  return out.map(x => (x.hint ? x : { label: x.label, ...(x.reps ? { reps: x.reps } : {}) }));
}

const TONES = ['arr', 'pray', 'fin', 'link'];
const s60 = (v, n = 60) => (typeof v === 'string' ? v.replace(/\s+/g, ' ').trim().slice(0, n) : '');
/** item.cue.sections (사람 · AI 가 넣은 것) → 칸 (모르는 칸은 버림) */
export function explicitSections(list) {
  if (!Array.isArray(list)) return [];
  return list.slice(0, 60).map(x => {
    const label = s60(x?.label, 24);
    if (!label) return null;
    const out = { label };
    if (s60(x.hint)) out.hint = s60(x.hint);
    const reps = Number(x.reps);
    if (Number.isInteger(reps) && reps > 1 && reps < 100) out.reps = reps;
    if (s60(x.note, 80)) out.note = s60(x.note, 80);
    if (TONES.includes(x.tone)) out.tone = x.tone;
    return out;
  }).filter(Boolean);
}
const words = s => (Array.isArray(s) ? s.map(String) : String(s || '').split(/[\s,/|·→>]+/)).map(x => x.trim()).filter(Boolean);
const TYPE_NAME = { bible: '성경', notice: '공지', text: '공지', title: '제목', blank: '빈 화면', image: '그림', video: '영상', audio: '음악', camera: '카메라', slideshow: '슬라이드쇼', pdf: 'PDF', youtube: '유튜브', web: '웹' };

/**
 * 큐시트 문서(payload) + 곡 문서들(id → payload) → 중계 큐 한 칸
 * { title, date, time, check:[], songs:[{no, title, key, kind, memo, sections:[…]}] }
 */
export function buildMeeting(cue, songs = {}) {
  const items = Array.isArray(cue?.items) ? cue.items.slice(0, 200) : [];
  let n = 0;
  const list = items.filter(it => it && !it.skip).map(it => {
    const type = String(it.type || '');
    const song = it.songId && songs[it.songId] ? songs[it.songId] : null;
    const title = String(it.title || song?.title || TYPE_NAME[type] || '순서').slice(0, 120);
    const memo = String(it.note || '').replace(/\s+/g, ' ').trim().slice(0, 200);
    const c = it.cue && typeof it.cue === 'object' ? it.cue : null;
    const given = explicitSections(c?.sections);
    const extra = c ? { start: s60(c.start), end: s60(c.end, 80), ...(TONES.includes(c.endTone) ? { endTone: c.endTone } : {}) } : {};
    const memo2 = [memo, s60(c?.memo, 200)].filter(Boolean).join(' · ');
    if (type === 'song' || type === 'hymn') {
      n += 1;
      if (given.length) return { no: String(n), title, key: s60(c.key, 8) || String(it.key || song?.key || '').slice(0, 8), kind: '', memo: memo2, start: '', end: '', ...extra, sections: given };
      const marks = words(it.partMarks).filter(x => x !== '-' && x !== '_');
      let names = words(it.order || song?.order);
      if (!names.length) names = lyricLabels(it.lyrics || song?.lyrics);
      const sections = marks.length ? sectionsOf(marks, false) : type === 'song' ? sectionsOf(names) : [];
      const key = String(it.key || song?.key || '').slice(0, 8);
      return { no: String(n), title, key, kind: '', memo, start: '', end: '', sections: sections.length ? sections : [{ label: '곡 전체' }], ...(sections.length ? {} : { whole: true }) };
    }
    if (given.length) return { no: '', title, key: '', kind: 'item', memo: memo2, start: '', end: '', ...extra, sections: given };
    const what = TYPE_NAME[type] || '';
    const ref = type === 'bible' && it.ref ? String(it.ref).slice(0, 60) : '';
    return { no: '', title, key: '', kind: 'item', memo: [ref, memo].filter(Boolean).join(' · '), start: '', end: '', sections: [{ label: what || '순서', ...(ref ? { hint: ref } : {}) }] };
  });
  const songsN = list.filter(x => x.kind !== 'item').length;
  return {
    title: String(cue?.name || '큐시트').slice(0, 120),
    date: String(cue?.serviceDate || ''),
    time: String(cue?.startTime || ''),
    check: [],
    stats: { songs: songsN, items: list.length },
    songs: list.length ? list : [{ no: '', title: '빈 큐시트', key: '', kind: 'item', memo: '', sections: [{ label: '—' }] }],
  };
}
