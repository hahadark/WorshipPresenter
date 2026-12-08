// 같은 와이파이 리모컨 화면(web/remote)을 중계용 public/ 으로 옮긴다. 화면 코드는 하나만 고치면 된다.
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const web = join(here, '..', 'web');
const out = join(here, 'public');
rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, 'wpui'), { recursive: true });

for (const [from, to] of [
  [join(web, 'remote/remote.js'), 'remote.js'],
  [join(web, 'remote/remote.css'), 'remote.css'],
  [join(web, 'shared/groups.js'), 'groups.js'],
  [join(web, 'shared/ui/wpweb.css'), 'wpui/wpweb.css'],
  [join(web, 'shared/ui/wpweb.js'), 'wpui/wpweb.js'],
  [join(web, 'shared/fonts/PretendardVariable.woff2'), 'wpui/pretendard.woff2'],
  [join(here, 'web/relay-link.js'), 'relay-link.js'],
]) copyFileSync(from, join(out, to));

let html = readFileSync(join(web, 'remote/index.html'), 'utf8');
// 같은 와이파이 안내 → 인터넷 중계 안내. 원본 글이 바뀌면 여기서 멈춰 알려 준다.
const swap = (re, to) => {
  if (!re.test(html)) throw new Error('web/remote/index.html 에서 못 찾음: ' + re);
  html = html.replace(re, to);
};
swap(/<h1 data-en="Enter the PIN">[^<]*<\/h1>/, '<h1 data-en="Enter the service number">예배 번호를 넣어 주세요</h1>');
swap(/<p data-en-html="The 6-digit number[^\n]*<\/p>/, '<p data-en-html="The 6-digit number under <b>Internet relay</b> in <b>Connect → Phone remote</b> on the control PC.">조작 PC 의 <b>연결 → 휴대폰 리모컨</b> 창, <b>인터넷 중계</b>에 보이는 숫자 6자리입니다.</p>');
swap(/aria-label="PIN"/, 'aria-label="예배 번호" data-en-label="Service number"');
swap(/<div class="help" data-en-html="[^\n]*<\/div>/, '<div class="help" data-en-html="Works over mobile data or any Wi-Fi. The PC needs an internet connection.">휴대폰 데이터나 다른 Wi-Fi 에서도 됩니다. PC 는 인터넷에 연결되어 있어야 합니다.</div>');
swap(/<span data-en="Check that this phone is on the same Wi-Fi[^\n]*?<\/span>/, '<span data-en="Check this phone\'s internet, and that the PC is online with Worship Presenter running.">휴대폰 인터넷과, PC 가 인터넷에 연결되어 워십프리젠터가 켜져 있는지 확인하세요.</span>');
swap(/<small data-en="Forget the PIN on this phone">[^<]*<\/small>/, '<small data-en="This phone leaves the service">이 휴대폰에서 연결 정보를 지웁니다</small>');
swap(/<script src="\/remote.js"><\/script>/, '<script src="/relay-link.js"></script>\n<script src="/remote.js"></script>');
writeFileSync(join(out, 'index.html'), html);

writeFileSync(join(out, '_headers'), `/*
  X-Content-Type-Options: nosniff
  X-Frame-Options: DENY
  Referrer-Policy: no-referrer
  X-Robots-Tag: noindex, nofollow
  Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src 'self' data: blob:; connect-src 'self' ws: wss:; frame-ancestors 'none'
`);
writeFileSync(join(out, 'robots.txt'), 'User-agent: *\nDisallow: /\n');
console.log('public/ 만듦');
