// 옛 구성원 줄에 통합 계정 번호(account_id)를 채운다 (연동 안내서 7절 순서 5). 기본은 계획만 보이고, --apply 를 줘야 쓴다.
//   node scripts/link-account.mjs --account <통합 계정 번호> --username <아이디> --member <members.id> [--member <id> …] [--env preview | --local] [--apply]
// - --member 는 계정 서비스 account_identities(provider='legacy:worship') 의 subject 로 넘겨 준 members.id.
// - 옮기기 전에 그 계정으로 들어와 새로 생긴 교회('account:<번호>')가 비어 있으면 그 사람 줄을 지우고 교회를 막는다. 자료가 있으면 멈춘다.
// - 열쇠 · 비밀번호 해시 · 전자우편 · 구글 번호는 읽지도 찍지도 않는다. 쓰기 전에 D1 을 내보내 둔다 (docs/web/account-login.md).
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { writeFileSync, rmSync, mkdirSync } from 'node:fs';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const q = s => `'${String(s).replace(/'/g, "''")}'`;

export function parseArgs(argv) {
  const a = { members: [], apply: false, env: '', local: false };
  for (let i = 0; i < argv.length; i++) {
    const k = argv[i];
    if (k === '--apply') a.apply = true;
    else if (k === '--local') a.local = true;
    else if (k === '--env') a.env = argv[++i];
    else if (k === '--account') a.account = argv[++i];
    else if (k === '--username') a.username = argv[++i];
    else if (k === '--member') a.members.push(argv[++i]);
    else throw new Error(`모르는 인자: ${k}`);
  }
  if (!UUID.test(a.account || '')) throw new Error('--account 에 통합 계정 번호(UUID)를 주세요.');
  if (!/^[a-z][a-z0-9_]{2,31}$/.test(a.username || '')) throw new Error('--username 에 통합 아이디를 주세요.');
  if (!a.members.length || a.members.some(m => !/^[A-Za-z0-9]{6,24}$/.test(m || ''))) throw new Error('--member 에 members.id 를 하나 이상 주세요.');
  if (a.env && a.env !== 'preview') throw new Error('--env 는 preview 만 됩니다 (없으면 운영).');
  return a;
}

/** 읽을 것: 이을 줄 · 이미 그 계정에 이어진 줄(그 교회에 쌓인 자료 수) */
export const readSql = a => `SELECT m.church_id, m.id, m.role, m.account_id, m.disabled_at, (m.subject = ${q('account:' + a.account)}) AS auto,
  (SELECT COUNT(*) FROM documents d WHERE d.church_id = m.church_id) + (SELECT COUNT(*) FROM drive_docs d WHERE d.church_id = m.church_id)
  + (SELECT COUNT(*) FROM assets x WHERE x.church_id = m.church_id) + (SELECT COUNT(*) FROM credentials c WHERE c.church_id = m.church_id)
  + (SELECT COUNT(*) FROM drive_accounts g WHERE g.church_id = m.church_id) + (SELECT COUNT(*) FROM bible_versions b WHERE b.church_id = m.church_id)
  + (SELECT COUNT(*) FROM members o WHERE o.church_id = m.church_id AND o.id <> m.id) AS data
  FROM members m WHERE m.id IN (${a.members.map(q).join(', ')}) OR m.account_id = ${q(a.account)}`;

/** 읽은 줄 → { steps:[{text, sql}], stop:[까닭] } */
export function plan(a, rows, now = Date.now()) {
  const steps = [], stop = [];
  for (const id of a.members) {
    const hit = rows.filter(r => r.id === id);
    if (hit.length !== 1) { stop.push(`members.id ${id}: ${hit.length ? '여러 교회에 있음' : '없음'}`); continue; }
    const r = hit[0];
    if (r.disabled_at) stop.push(`${r.church_id}/${id}: 지운 사람 줄`);
    else if (r.account_id === a.account) steps.push({ text: `${r.church_id}/${id} (${r.role}): 이미 이어짐`, sql: null });
    else if (r.account_id) stop.push(`${r.church_id}/${id}: 다른 계정에 이어져 있음`);
    else steps.push({ text: `${r.church_id}/${id} (${r.role}) ← ${a.username}`, sql: `UPDATE members SET account_id = ${q(a.account)}, account_username = ${q(a.username)} WHERE church_id = ${q(r.church_id)} AND id = ${q(id)} AND account_id IS NULL` });
  }
  for (const r of rows.filter(x => x.auto && x.account_id === a.account && !a.members.includes(x.id))) {
    if (r.data) { stop.push(`${r.church_id}: 이 계정으로 새로 생긴 교회에 자료가 있음 (${r.data}건) — 사관님께 여쭌 뒤에`); continue; }
    steps.push({ text: `${r.church_id}: 빈 새 교회 — 사람 줄 지우고 교회 막기`, sql: `DELETE FROM members WHERE church_id = ${q(r.church_id)} AND id = ${q(r.id)}` });
    steps.push({ text: `${r.church_id}: 교회 막기`, sql: `UPDATE churches SET disabled_at = ${Number(now)} WHERE id = ${q(r.church_id)}` });
  }
  // 새 줄 정리를 먼저
  steps.sort((x, y) => Number(/^UPDATE members/.test(x.sql || '')) - Number(/^UPDATE members/.test(y.sql || '')));
  return { steps, stop };
}

function main() {
  const a = parseArgs(process.argv.slice(2));
  const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
  const wrangler = join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js');
  let name = 'worshippresenter-web', extra = [], tmp = null;
  if (a.env === 'preview') { name = 'worshippresenter-web-preview'; extra = ['--env', 'preview']; }
  else if (!a.local) {
    const id = process.env.WP_D1_DATABASE_ID || '';
    if (!/^[0-9a-f-]{36}$/.test(id)) throw new Error('운영은 WP_D1_DATABASE_ID 를 주세요.');
    mkdirSync(join(cloud, '.secrets'), { recursive: true });
    tmp = join(cloud, '.secrets', `link-${Date.now()}.json`);
    writeFileSync(tmp, JSON.stringify({ name: 'link', d1_databases: [{ binding: 'DB', database_name: name, database_id: id }] }));
    extra = ['-c', tmp];
  }
  const d1 = sql => JSON.parse(execFileSync(process.execPath, [wrangler, 'd1', 'execute', name, a.local ? '--local' : '--remote', ...extra, '--json', '--command', sql], { cwd: cloud, encoding: 'utf8', env: { ...process.env, WRANGLER_SEND_METRICS: 'false' } }));
  try {
    const { steps, stop } = plan(a, d1(readSql(a))[0].results);
    console.log(`대상: ${name}${a.local ? ' (로컬)' : ''}`);
    for (const s of steps) console.log('  ' + s.text);
    for (const s of stop) console.log('  멈춤: ' + s);
    if (stop.length) { process.exitCode = 1; return; }
    const sql = steps.filter(s => s.sql).map(s => s.sql);
    if (!sql.length) return console.log('쓸 것이 없습니다.');
    if (!a.apply) return console.log('계획만 보였습니다. 실제로 쓰려면 --apply 를 붙이세요.');
    d1(sql.join('; '));
    console.log(`썼습니다 (${sql.length}개).`);
  } finally {
    if (tmp) rmSync(tmp, { force: true });
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
