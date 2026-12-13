// R20 round-3: F-133 browser-observed proof with a real headless Chrome.
//
// Drives Chrome over CDP: loads the host-served /desktop.html from the real
// `serve` process, instruments window.WebSocket BEFORE page scripts run, and
// reports the browser's own view of the handshake (did it open? did the server
// select a subprotocol the client never requested? did it error?) plus the
// noVNC status text. The RFB peer is the PATH-shim fake RFB 3.8 server: the
// browser, the WebSocket, the page, the token injection and the Rust bridge are
// real; only the Lima instance lookup and the Xvnc/RFB server are faked.
//
// argv: SERVE_PORT CDP_PORT CHROME_PATH PROFILE_DIR RESULT_JSON SSH_LOG
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';

const [servePort, cdpPort, chromePath, profileDir, outJson, sshLog] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, cond, detail) => {
  results.push(Boolean(cond));
  console.log(`${cond ? 'PASS' : 'FAIL'} ${name} :: ${detail}`);
};

const chrome = spawn(chromePath, [
  '--headless', '--no-sandbox', '--disable-gpu', '--disable-crashpad',
  '--no-first-run', '--no-default-browser-check', '--disable-background-networking',
  `--user-data-dir=${profileDir}`,
  `--remote-debugging-port=${cdpPort}`,
  'about:blank',
], { stdio: ['ignore', 'ignore', 'pipe'] });
let chromeErr = '';
chrome.stderr.on('data', (d) => { chromeErr += d.toString(); });
const finish = (code) => { try { chrome.kill('SIGKILL'); } catch {} process.exit(code); };
process.on('uncaughtException', (e) => { console.error('DRIVER ERROR:', e); finish(2); });

async function waitCdp() {
  for (let i = 0; i < 120; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${cdpPort}/json/version`);
      if (r.ok) return await r.json();
    } catch {}
    await sleep(100);
  }
  throw new Error('CDP endpoint never came up');
}

const ver = await waitCdp();
const target = await (await fetch(`http://127.0.0.1:${cdpPort}/json/new?about:blank`, { method: 'PUT' })).json();
const ws = new WebSocket(target.webSocketDebuggerUrl);
let nextId = 1;
const pending = new Map();
ws.addEventListener('message', (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
  }
});
await new Promise((resolve, reject) => {
  ws.addEventListener('open', resolve, { once: true });
  ws.addEventListener('error', reject, { once: true });
});
const send = (method, params = {}) => new Promise((resolve, reject) => {
  const id = nextId++;
  pending.set(id, { resolve, reject });
  ws.send(JSON.stringify({ id, method, params }));
});
const evalJs = async (expression) => {
  const r = await send('Runtime.evaluate', { expression, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
  return r.result.value;
};

await send('Page.enable');
await send('Runtime.enable');
await send('Page.addScriptToEvaluateOnNewDocument', {
  source: `
    (() => {
      const Orig = window.WebSocket;
      window.__wslog = [];
      function Patched(url, protocols) {
        const rec = {url: String(url), requestedProtocols: protocols === undefined ? null : protocols};
        window.__wslog.push(rec);
        const sock = new Orig(url, protocols);
        sock.addEventListener('open', () => {
          rec.open = true;
          rec.selectedProtocol = sock.protocol;
          rec.extensions = sock.extensions;
        });
        sock.addEventListener('error', () => { rec.error = true; });
        sock.addEventListener('close', (e) => {
          rec.close = {code: e.code, reason: e.reason, wasClean: e.wasClean};
        });
        return sock;
      }
      Patched.prototype = Orig.prototype;
      Object.setPrototypeOf(Patched, Orig);
      Object.defineProperty(Patched, 'CONNECTING', {value: 0});
      Object.defineProperty(Patched, 'OPEN', {value: 1});
      Object.defineProperty(Patched, 'CLOSING', {value: 2});
      Object.defineProperty(Patched, 'CLOSED', {value: 3});
      window.WebSocket = Patched;
    })();
  `,
});

await send('Page.navigate', { url: `http://127.0.0.1:${servePort}/desktop.html` });
await sleep(300);
let status = null;
let wslogRaw = '[]';
for (let i = 0; i < 150; i++) {
  status = await evalJs(`document.getElementById('desktop-status')?.textContent ?? null`);
  wslogRaw = await evalJs(`JSON.stringify(window.__wslog ?? [])`);
  const settled = status === '已连接' ||
    status === '连接中断——桌面未在运行？' ||
    (status || '').startsWith('安全协商失败');
  if (settled) break;
  await sleep(100);
}
const tokenLen = await evalJs(`document.querySelector('meta[name="creance-token"]')?.content?.length ?? 0`);
const wslog = JSON.parse(wslogRaw || '[]');
const first = wslog[0] || {};
const chromeWsErrors = chromeErr.split('\n').filter((l) => /websocket|handshake/i.test(l));
let ssh = '';
try { ssh = readFileSync(sshLog, 'utf8'); } catch {}

check('desktop viewer page loaded from serve with injected token', tokenLen === 48,
  `token_meta_len=${tokenLen}`);
check('noVNC completed the RFB handshake: status is 已连接', status === '已连接',
  `status=${JSON.stringify(status)}`);
check('browser WebSocket opened (pre-fix: 1006 handshake failure)', first.open === true,
  `open=${first.open}`);
check('client requested NO subprotocol; browser did not reject the handshake',
  Array.isArray(first.requestedProtocols) && first.requestedProtocols.length === 0,
  `requestedProtocols=${JSON.stringify(first.requestedProtocols)}`);
check('server selected no subprotocol (F-133 fixed)', first.selectedProtocol === '',
  `selectedProtocol=${JSON.stringify(first.selectedProtocol)}`);
check('browser reported no WebSocket error', first.error !== true, `error=${first.error}`);
check('Chrome stderr has no WebSocket/handshake error lines', chromeWsErrors.length === 0,
  JSON.stringify(chromeWsErrors.slice(0, 3)));
check('real bridge spawned fake ssh with -W 127.0.0.1:5900', ssh.includes('-W 127.0.0.1:5900'),
  `ssh_log_bytes=${ssh.length}`);
check('RFB 3.8 exchange reached SERVERINIT through the bridge',
  ssh.includes('CLIENT_VER RFB 003.008') && ssh.includes('SERVERINIT_SENT'),
  'CLIENT_VER + SERVERINIT_SENT');

const result = {
  chromeVersion: ver.Browser,
  pageStatus: status,
  tokenMetaLength: tokenLen,
  wslog,
  chromeWsErrors,
  sshShimLog: ssh.split('\n').filter(Boolean).slice(0, 6),
};
writeFileSync(outJson, JSON.stringify(result, null, 2));

const failed = results.filter((x) => !x).length;
console.log(`\nSUMMARY: ${results.length - failed}/${results.length} browser checks passed`);
finish(failed ? 1 : 0);
