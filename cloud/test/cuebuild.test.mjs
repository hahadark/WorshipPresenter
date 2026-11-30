// 교회별 중계 큐 자료 만들기 (cue/build.mjs): 어느 큐시트든 · 부를 순서 → 칸 · 부분 표시 · 사람/AI 가 넣은 item.cue · 설치판 신호 맞추기
import test from 'node:test';
import assert from 'node:assert/strict';
import { buildMeeting, lyricLabels, sectionsOf } from '../src/cue/build.mjs';
import { matchSignal } from '../src/cue/follow.mjs';

test('부를 순서 → 칸: 이어지는 같은 부분은 ×N, 이름은 V1 · C · B', () => {
  assert.deepEqual(sectionsOf(['1절', '후렴', '후렴', '2절', 'Bridge', '후렴']).map(s => s.label + (s.reps ? `x${s.reps}` : '')), ['V1', 'Cx2', 'V2', 'B', 'C']);
  assert.deepEqual(sectionsOf(['Verse', 'Chorus']).map(s => [s.label, s.hint]), [['V', '절'], ['C', '후렴']]);
  assert.deepEqual(lyricLabels('[1절]\n가\n\n[C]\n코드 아님\n\n[후렴]\n나'), ['1절', '후렴'], '[C] 는 기타 코드라 이름표가 아님 (설치판과 같게)');
});

test('어느 큐시트든: 찬양 · 찬송가(부분 표시) · 다른 순서, 곡 문서의 순서 · Key', () => {
  const m = buildMeeting({ name: '수요 기도회', serviceDate: '2026-12-02', startTime: '19:30', items: [
    { type: 'title', title: '여는 기도' },
    { type: 'song', title: '곡 하나', songId: 's1' },
    { type: 'hymn', title: '찬송가 268장', partMarks: '1 1 C 2 C' },
    { type: 'song', title: '이름표 없는 곡', lyrics: '가\n\n나' },
    { type: 'bible', title: '봉독', ref: '시23' },
    { type: 'notice', title: '광고', skip: true },
  ] }, { s1: { title: '곡 하나', key: 'G', order: '1절 후렴 2절 후렴' } });
  assert.equal(m.title, '수요 기도회');
  assert.deepEqual(m.stats, { songs: 3, items: 5 }, '건너뛴 순서는 뺌');
  assert.deepEqual(m.songs.map(s => s.no), ['', '1', '2', '3', '']);
  assert.equal(m.songs[1].key, 'G');
  assert.deepEqual(m.songs[2].sections.map(s => s.label + (s.reps ? `x${s.reps}` : '')), ['V1', 'C', 'V2', 'C'], '부분 표시는 슬라이드마다라 같은 부분 여러 장 = 한 칸');
  assert.ok(m.songs[3].whole, '부분을 모르면 곡 전체 한 칸');
  assert.equal(m.songs[4].kind, 'item');
  assert.equal(m.songs[4].sections[0].hint, '시23');
});

test('사람 · AI 가 넣은 item.cue 가 먼저: 신호 색 · 메모 · 끝 신호, 모르는 칸은 버림', () => {
  const m = buildMeeting({ items: [{ type: 'song', title: '괴로울 때 주님의 얼굴 보라', order: '1절 후렴', cue: {
    key: 'A', start: '건반', end: '합심기도', endTone: 'pray', memo: '위클레시아 버전',
    sections: [{ label: 'V1', hint: '1절' }, { label: 'C', reps: 3, hint: '후렴' }, { label: 'C', note: '목소리만', tone: 'arr', evil: '<script>' }, { label: '' }],
  } }] });
  const s = m.songs[0];
  assert.deepEqual(s.sections, [{ label: 'V1', hint: '1절' }, { label: 'C', hint: '후렴', reps: 3 }, { label: 'C', note: '목소리만', tone: 'arr' }]);
  assert.deepEqual([s.key, s.start, s.end, s.endTone, s.memo], ['A', '건반', '합심기도', 'pray', '위클레시아 버전']);
});

test('설치판 신호를 걸어 둔 큐시트 안에서 맞춤 (신년성회와 같은 규칙)', () => {
  const meeting = buildMeeting({ items: [{ type: 'song', title: '주님의 영광 나타나도다', order: '1절 후렴 후렴 후렴 2절 후렴' }, { type: 'song', title: '열려라 에바다', order: 'V C B C' }] });
  const data = { meetings: [meeting] };
  const parts = ['1절', '후렴', '후렴', '후렴', '2절', '후렴'];
  const r = matchSignal(data, { m: 0, s: 0, x: 0 }, { title: '주님의 영광 나타나도다', label: '후렴', part: 3, parts });
  assert.deepEqual([r.result, r.pos.x], ['applied', 1], '후렴 ×3 은 한 칸에 머묾');
  const r2 = matchSignal(data, r.pos, { title: '열려라 에바다 (G)', label: 'B', part: 2, parts: ['V', 'C', 'B', 'C'] });
  assert.deepEqual([r2.result, r2.pos.s, r2.pos.x], ['applied', 1, 2]);
  assert.equal(matchSignal(data, r2.pos, { title: '없는 곡', label: 'V1' }).result, 'nomatch');
});
