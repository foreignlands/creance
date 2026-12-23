import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { createWorkbenchRefresh } from '../workbench/refresh';
import { dismissOperation, pendingOperation, provision, recentHistory, reviewOperation } from '../api/operations';
import { readinessText } from '../api/status';

const $ = id => document.getElementById(id);
const esc = s => String(s).replace(/[&<>"']/g, c =>
  ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
function log(m, isErr) {
  const d = document.createElement('div');
  if (isErr) d.className = 'err-line';
  const t = document.createElement('span');
  t.className = 't';
  t.textContent = new Date().toLocaleTimeString();
  d.append(t, m);
  const L = $('log');
  L.prepend(d);
  while (L.children.length > 200) L.lastChild.remove();
}
// 变更请求令牌（STRICT-REVIEW §5.3）：serve 把随机令牌注入页面 meta，
// 所有 POST 附 x-creance-token。跨域页面读不到 meta，伪造会触发预检。
function creanceToken() {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') || '';
}
async function j(url, body) {
  const r = await fetch(url, body ? {method:'POST', headers:{'Content-Type':'application/json','x-creance-token':creanceToken()}, body: JSON.stringify(body)} : undefined);
  const v = await r.json().catch(() => ({}));
  if (!r.ok) {
    const err = new Error(v.error || r.statusText);
    err.data = v;
    throw err;
  }
  return v;
}
const dot = (cls, label) => `<span class="dot ${cls}"></span>${esc(label)}`;
const statusFields = ['instance', 'applied', 'core', 'route', 'nodes', 'tz', 'gate', 'runtime', 'exit'];
const readinessRowLabels = {environment:'环境', network:'网络', security_check:'安全检查'};
const readinessStateLabels = {ok:'已确认', unknown:'未知', attention:'需关注', down:'不可用'};
const nextAction = document.createElement('button');
nextAction.type = 'button';
nextAction.hidden = true;
const viewCurrent = document.createElement('button');
viewCurrent.type = 'button';
viewCurrent.textContent = '查看当前状态';
viewCurrent.className = 'ghost';
viewCurrent.hidden = true;
const historyHint = document.createElement('details');
historyHint.className = 'hint';
$('readiness-rows').after(nextAction, viewCurrent, historyHint);
let recommendation;
let acting = false;
let needsRecheck = !!pendingOperation();
let historyTurn = 0, listTurn = 0;
async function loadHistoryList() {
  const turn = ++listTurn;
  const { heading, entries, expired } = await recentHistory();
  if (turn !== listTurn) return;
  historyHint.innerHTML = `<summary>${esc(heading)}</summary>` +
    entries.map(entry => `<p>${esc(entry)}</p>`).join('') +
    `<button type="button" class="ghost">${expired ? '刷新页面' : '重新读取记录'}</button>`;
  historyHint.onclick = event => {
    if (event.target.tagName !== 'BUTTON') return;
    if (expired) window.location.reload();
    else void loadHistoryList();
  };
}
async function readHistory() {
  const turn = ++historyTurn;
  const pending = pendingOperation();
  void loadHistoryList();
  if (!pending) return;
  const message = await reviewOperation(pending);
  if (turn === historyTurn) $('status-err').textContent = message;
}
viewCurrent.onclick = () => {
  if (acting || viewCurrent.hidden) return;
  ++historyTurn;
  dismissOperation();
  needsRecheck = false;
  $('status-err').textContent = '';
  renderRecommendation();
  void refresh();
};
nextAction.onclick = async () => {
  if (acting || !recommendation || nextAction.disabled) return;
  if (recommendation.id === 'open_agents') {
    $('agent-list').tabIndex = -1;
    $('agent-list').focus();
    return;
  }
  acting = true;
  nextAction.disabled = true;
  ++historyTurn;
  $('status-err').textContent = '';
  try {
    if (needsRecheck && pendingOperation()) {
      await readHistory();
    } else if (recommendation.id === 'start_environment') {
      const failure = await provision('up', { signal: new AbortController().signal });
      void loadHistoryList();
      if (failure) {
        needsRecheck = true;
        renderRecommendation();
        $('status-err').textContent = failure;
      }
    } else {
      needsRecheck = false;
    }
    await refresh();
  } finally {
    acting = false;
    nextAction.disabled = false;
  }
};
function renderRecommendation(action) {
  // Background polling must not turn a manual recheck back into a write.
  const next = needsRecheck ? { id: 'refresh_status', label: '重新检查' } : action;
  recommendation = ['start_environment', 'refresh_status', 'open_agents'].includes(next?.id) ? next : null;
  nextAction.hidden = !recommendation;
  nextAction.textContent = recommendation?.label || '';
  viewCurrent.hidden = !needsRecheck || !pendingOperation();
}
function renderReadiness(readiness) {
  const {title, desc, reminders, action} = readinessText(readiness);
  $('readiness-label').textContent = title;
  $('readiness-reason').textContent = desc;
  renderRecommendation(action);
  const rows = Array.isArray(readiness?.rows) ? readiness.rows.filter(row => row && typeof row.evidence === 'string') : [];
  $('readiness-rows').innerHTML = rows.map(row =>
    `<div class="row"><span class="k">${esc(readinessRowLabels[row.id] || row.id)}</span><span class="v">${esc(readinessStateLabels[row.state] || '未知')} · ${esc(row.evidence)}</span></div>`
  ).join('') + reminders.map(text => `<p class="hint">${esc(text)}</p>`).join('');
}

const refresh = createWorkbenchRefresh({
  status(s) {
    if (!s) {
      $('live').classList.add('off');
      $('live').textContent = '暂无法读取状态';
      for (const field of statusFields) $(`st-${field}`).textContent = '—';
      renderReadiness(null);
      $('node-list').textContent = '等待状态恢复后读取节点列表';
      return;
    }
    renderReadiness(s.readiness);
    $('node-list').textContent = '正在读取节点列表…';
    $('live').classList.remove('off');
    $('live').textContent = 'serve 在线';
    $('st-instance').textContent = s.instance || '—';
    const storeUnknown = s.store_state === 'unknown';
    $('st-applied').innerHTML = storeUnknown ? dot('none','未知') : s.applied ? dot('ok','已应用') : dot('warn','未确认应用');
    $('st-core').innerHTML = s.core_state === 'running' ? dot('ok','运行中') : dot('none','未知');
    $('st-route').textContent = storeUnknown ? '未知' : (s.route || []).join(' → ') || '—';
    $('st-nodes').textContent = storeUnknown ? '未知' : s.nodes;
    $('st-tz').textContent = `${s.timezone || ''} · ${s.locale || ''}`;
    const gateState = s.gate?.state || 'unknown';
    const lease = typeof s.gate?.lease_remaining_s === 'number' && s.gate.lease_remaining_s > 0
      ? ` · 租约 ${Math.ceil(s.gate.lease_remaining_s / 60)} 分钟`
      : '';
    const wireLabels = {off:'关闭', syncing:'同步中', ready:'就绪', degraded:'退化', unknown:'未知'};
    const wire = s.gate?.wire?.state ? ` · 通道${wireLabels[s.gate.wire.state] || s.gate.wire.state}` : '';
    const cap = (gateState === 'open' || gateState === 'checking')
      && typeof s.gate?.open_for_s === 'number'
      && typeof s.gate?.max_open_s === 'number'
      ? ` · 授权 ${Math.ceil(Math.max(0, s.gate.max_open_s - s.gate.open_for_s) / 60)} 分钟`
      : '';
    $('st-gate').textContent = s.gate?.epoch == null ? '未知' : `${gateState}${lease}${cap}${wire}`;
    const ownershipLabels = {
      'backend-managed': '后端托管网络',
      'host-held-endpoint': '宿主持有端点',
      'user-mode-nat': 'NAT',
      'no-runtime-network': '无运行时网卡'
    };
    if (s.runtime) {
      const booted = typeof s.runtime.boot_network_mode === 'string';
      const ownership = s.runtime.boot_network_ownership || s.runtime.network_ownership;
      const control = s.runtime.boot_control_transport ? ` · 控制 ${s.runtime.boot_control_transport}` : '';
      const suffix = s.vm_state === 'unknown' ? ' · 运行状态未知'
        : booted ? '' : (s.vm_running ? ' · 未记录启动契约' : ' · 默认能力');
      $('st-runtime').textContent = `${s.runtime.backend} · ${ownershipLabels[ownership] || ownership}${control}${suffix}`;
    } else {
      $('st-runtime').textContent = '—';
    }
    $('st-exit').textContent = s.exit
      ? `${s.exit.ip || '—'} · ${s.exit.country || '未知'} · ${new Date((s.exit.observed_at || 0) * 1000).toLocaleTimeString()}`
      : '尚未验证';
  },
  nodes(s, nodes) {
    if (nodes === null) {
      $('node-list').innerHTML = '<div class="empty">暂无法读取节点列表</div>';
      return;
    }
    if (wizardShouldShow(s, nodes) && $('wizard').style.display !== 'flex') openWizard();
    $('node-list').innerHTML = nodes.length ? nodes.map(n =>
      `<div class="node ${n.id === s.selected ? 'sel' : ''}" data-id="${esc(n.id)}">
        <span class="n">${esc(n.name)}</span>
        ${n.id === s.selected ? '<span class="pill ok cur">当前</span>' : ''}
        <span class="t">${esc(n.type)} · ${esc(n.source)}</span></div>`).join('')
      : '<div class="empty">暂无节点 — 先在上方导入订阅</div>';
  },
});
function busy(btn, on) {
  document.querySelectorAll('button').forEach(b => b.disabled = on || (b === nextAction && acting));
  if (btn) btn.classList.toggle('busy', on);
}
async function selectNode(id, name) {
  busy(null, true);
  try {
    const r = await j('/api/network-verify', {node: id});
    log(`已选择并验证节点「${name || id}」：出口 ${r.ip || '未知'} · ${r.country || '未知'}${r.bound ? ` · 绑定 ${r.bound}` : ''}`);
    try {
      const st = await j('/api/status');
      if (st.core_state !== 'running') {
        log('→ 暂时无法确认核心状态，请重新检查');
      } else {
        log('→ 核心运行中，新出口已生效；可用「出口检查」验证连通');
      }
    } catch (_) {}
  }
  catch (e) { log('应用失败: ' + e.message + ' → 若提示配置问题，检查 config 中的代理与 DNS 设置', true); }
  busy(null, false);
  refresh();
}
function advise(e, el, hostdl) {
  // 文案即引导：错误后给出下一步动作而非死路
  let msg = e.message;
  if (/代理|proxy|SOCKS/i.test(msg) && !hostdl) {
    msg += '\n→ 还没有可用代理？勾选「通过主机网络下载」重试；已有订阅则在节点列表先选一个节点。';
  } else if (/无法识别订阅格式|YAML/i.test(msg)) {
    msg += '\n→ 确认链接复制完整；或在右侧用「粘贴或文件」直接导入内容。';
  } else if (/超时|timeout|连接/i.test(msg) && !hostdl) {
    msg += '\n→ 若是首次配置无代理可用，勾选「通过主机网络下载」。';
  }
  el.textContent = msg;
}
async function importSub(btn) {
  $('import-err').textContent = '';
  const name = $('sub-name').value.trim(), url = $('sub-url').value.trim();
  const hostdl = $('sub-hostdl').checked;
  if (!name || !url) { $('import-err').textContent = '名称与 URL 均不能为空'; return; }
  busy(btn, true);
  try {
    const r = await j('/api/proxy/import', {name, url, host_download: hostdl});
    log(`导入成功，共 ${r.nodes} 个节点 — 在下方点击一个节点即可应用`);
    $('sub-url').value = '';
  } catch (e) { advise(e, $('import-err'), hostdl); log('导入失败: ' + e.message, true); }
  busy(btn, false);
  refresh();
}
async function importPaste(btn) {
  $('paste-err').textContent = '';
  const name = $('paste-name').value.trim(), content = $('paste-content').value.trim();
  if (!name || !content) { $('paste-err').textContent = '名称与内容均不能为空'; return; }
  busy(btn, true);
  try {
    const r = await j('/api/proxy/import-paste', {name, content});
    log(`导入成功，共 ${r.nodes} 个节点`);
    $('paste-content').value = '';
  } catch (e) { $('paste-err').textContent = e.message + '\n→ 支持 Clash YAML（proxies: 开头）或分享链接每行一条。'; log('导入失败: ' + e.message, true); }
  busy(btn, false);
  refresh();
}
$('file-pick').addEventListener('change', async e => {
  const f = e.target.files[0];
  if (!f) return;
  if (f.size > 8 * 1024 * 1024) { $('paste-err').textContent = '文件超过 8 MiB 上限'; return; }
  $('paste-content').value = await f.text();
  if (!$('paste-name').value.trim()) $('paste-name').value = f.name.replace(/\.(yaml|yml|txt)$/i, '');
  e.target.value = '';
});
async function scanLocal(btn) {
  $('scan-err').textContent = '';
  busy(btn, true);
  try {
    const r = await j('/api/proxy/scan-local');
    const list = $('scan-list');
    if (!r.found.length) {
      list.innerHTML = '<div class="hint">未发现本机 Clash 系配置 — 如果你用的订阅在其他客户端里，可以直接粘贴分享链接到上方。</div>';
    } else {
      list.textContent = '';
      for (const {path} of r.found) {
        const row = document.createElement('div');
        row.className = 'scan-item';
        const file = document.createElement('span');
        file.className = 'p';
        file.textContent = file.title = path;
        const name = document.createElement('input');
        name.placeholder = '来源名称';
        name.value = '迁移配置';
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'ghost';
        button.textContent = '导入';
        button.onclick = () => importLocal(button, path, name.value.trim() || '迁移配置');
        row.append(file, name, button);
        list.append(row);
      }
    }
  } catch (e) { $('scan-err').textContent = e.message; }
  busy(btn, false);
}
async function importLocal(btn, path, name) {
  $('scan-err').textContent = '';
  busy(btn, true);
  try {
    const r = await j('/api/proxy/import-local', {path, name});
    log(`迁移成功，共 ${r.nodes} 个节点`);
    $('scan-list').innerHTML = '';
  } catch (e) { $('scan-err').textContent = e.message; log('迁移失败: ' + e.message, true); }
  busy(btn, false);
  refresh();
}
async function act(btn, path, okMsg, errMsg) {
  $('status-err').textContent = '';
  busy(btn, true);
  try {
    const r = await j(path, {});
    log(okMsg || (path + ' 成功'));
    if (Array.isArray(r?.stages)) {
      r.stages.forEach(st => log(`检查 ${st.id}: ${st.state} — ${st.detail}`, st.state === 'failed'));
    }
  }
  catch (e) {
    if (e.message.includes('尚未绑定')) { offerBind(e.message); }
    else $('status-err').textContent = e.message;
    log((errMsg ? errMsg + ' — ' : '') + path + ' 失败: ' + e.message, true);
    if (Array.isArray(e.data?.stages)) {
      e.data.stages.forEach(st => log(`检查 ${st.id}: ${st.state} — ${st.detail}`, st.state === 'failed'));
    }
  }
  busy(btn, false);
  refresh();
}
// 出口绑定确认（0.9.2）：动态政策要求用户显式确认出口国别——这是
// 安全决策，必须用户亲手点。确认后提示重新检查（绑定本身不开闸）。
function offerBind(msg) {
  const el = $('status-err');
  el.innerHTML = '';
  const span = document.createElement('span');
  span.textContent = '首次使用需要确认出口地区。';
  const btn = document.createElement('button');
  btn.className = 'ghost';
  btn.style.marginLeft = '8px';
  btn.textContent = '观测并绑定出口地区';
  btn.onclick = async () => {
    busy(btn, true);
    try {
      const r = await j('/api/exit-bind', {});
      log('出口已绑定：' + r.country + '（' + r.ip + '）——请再次点击「出口检查」开闸');
      el.textContent = '已绑定 ' + r.country + '，请再次点击「出口检查」。';
    } catch (e2) { el.textContent = e2.message; }
    busy(btn, false);
  };
  el.appendChild(span);
  el.appendChild(btn);
}
$('node-list').addEventListener('click', e => {
  const row = e.target.closest('.node');
  if (row) selectNode(row.dataset.id, row.querySelector('.n')?.textContent);
});
const KIND_COLOR = {cli:'#34c759', desktop:'#af52de', web:'#0071e3'};
let agentsCache = [];
const pendingAgents = new Set();
// Desktop applications and the browser share one X session.
const sharedDesktop = Symbol('desktop');
async function refreshAgents() {
  try {
    agentsCache = await j('/api/agents');
    $('agent-list').innerHTML = agentsCache.map(a =>
      `<div class="side-item" data-id="${esc(a.id)}" title="${esc(a.note)}">
        <span class="ico" style="background:${KIND_COLOR[a.kind]||'#86868b'}">${esc(a.name.slice(0,1).toUpperCase())}</span>
        ${esc(a.name)}<span class="st" id="ast-${esc(a.id)}"></span>${a.updatable ? `<button type="button" class="ghost agent-update" data-update="1" aria-label="检查并更新 ${esc(a.name)}">更新</button>` : ''}</div>`).join('');
  } catch (e) { $('agent-list').innerHTML = '<div class="empty" style="padding:8px">加载失败</div>'; }
}
$('agent-list').addEventListener('click', async e => {
  const row = e.target.closest('.side-item');
  if (!row || !row.dataset.id) return;
  const a = agentsCache.find(x => x.id === row.dataset.id);
  if (!a) return;
  const key = a.kind === 'cli' ? a.id : sharedDesktop;
  if (pendingAgents.has(key)) {
    if (key === sharedDesktop) log('来宾桌面正在处理另一项操作，请稍后再试');
    return;
  }
  const updating = Boolean(e.target.closest('[data-update]')?.dataset?.update);
  if (updating && !a.updatable) return;
  if (updating && activeTerminal?.agentId === a.id && activeTerminal.socket.readyState < 2) {
    log(a.name + ' 正在终端中运行，请先结束会话再更新。', true);
    return;
  }
  pendingAgents.add(key);
  row.classList.add('busy');
  try {
    // 懒安装逻辑：先检测；未装→安装；已装→启动
    const d = await j('/api/agents/detect', {id: a.id});
    if (typeof d.installed !== 'boolean') throw Error('无法确认安装状态，请重新检查');
    if (!d.installed) {
      $('ast-' + a.id).textContent = '';
      $('ast-' + a.id).classList.remove('inst');
      if (updating) {
        log(a.name + ' 尚未安装，请先点击 Agent 名称安装。', true);
        return;
      }
      if (!a.installable) {
        log(a.name + (a.kind === 'web'
          ? ' 的桌面通道不可用，请检查来宾桌面组件。'
          : ' 需在来宾中预装或手工安装。' + a.note), true);
        return;
      }
      log(a.kind === 'desktop'
        ? '正在来宾中下载并验证 ' + a.name + '，完成后请再次点击启动。'
        : '正在安装 ' + a.name + '（guest 内执行，可能需要几分钟）…');
      $('ast-' + a.id).textContent = '安装中';
      const result = await j('/api/agents/install', {id: a.id});
      if (result.ok !== true) throw Error('尚未确认安装结果，请重新检查');
      log(a.name + ' 安装完成——再次点击启动');
      $('ast-' + a.id).textContent = '已装';
      $('ast-' + a.id).classList.add('inst');
    } else if (updating) {
      $('ast-' + a.id).textContent = '更新中';
      const result = await j('/api/agents/update', {id: a.id});
      if (result.ok !== true || typeof result.before !== 'string' || typeof result.after !== 'string' || typeof result.changed !== 'boolean') {
        throw Error('尚未确认更新结果，请重新检查');
      }
      $('ast-' + a.id).textContent = '已装';
      $('ast-' + a.id).classList.add('inst');
      log(a.name + (result.changed ? ' 版本变化：' + result.before + ' → ' + result.after : ' 更新检查完成，版本未变：' + result.after));
    } else {
      $('ast-' + a.id).textContent = '已装';
      $('ast-' + a.id).classList.add('inst');
      if (a.kind === 'cli') {
        openTerm(a);
      } else {
        await openDesk(a);
      }
    }
  } catch (e2) {
    log(a.name + ': ' + e2.message, true);
    $('ast-' + a.id).textContent = '';
    $('ast-' + a.id).classList.remove('inst');
    if (updating) {
      try {
        if ((await j('/api/agents/detect', {id: a.id})).installed === true) {
          $('ast-' + a.id).textContent = '已装';
          $('ast-' + a.id).classList.add('inst');
        }
      } catch (_) { /* do not report stale installation state */ }
    }
  } finally {
    pendingAgents.delete(key);
    row.classList.remove('busy');
  }
});
let activeTerminal = null;
function openTerm(a) {
  closeTerm();
  $('term-card').style.display = '';
  $('term-title').textContent = a.name + ' · guest 内终端';
  const terminal = new Terminal({cursorBlink:true, fontSize:13, theme:{background:'#000000'}});
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  terminal.open($('term-box'));
  fit.fit();
  const proto = location.protocol === 'https:' ? 'wss' : 'ws';
  const dims = fit.proposeDimensions() || {cols:80, rows:24};
  const socket = new WebSocket(`${proto}://${location.host}/api/term?agent=${encodeURIComponent(a.id)}&cols=${dims.cols}&rows=${dims.rows}&token=${encodeURIComponent(creanceToken())}`);
  activeTerminal = { terminal, socket, fit, agentId: a.id };
  const current = () => activeTerminal?.socket === socket;
  // WebGL renderer: flood output no longer repaints through the default renderer
  // path. It is lazy-loaded so the workbench shell does not pay the parse
  // cost before the first terminal. Failure is non-fatal—the terminal stays
  // on xterm's default renderer.
  import('@xterm/addon-webgl').then(({ WebglAddon }) => {
    if (current()) terminal.loadAddon(new WebglAddon());
  }).catch(() => { if (current()) log('WebGL 渲染不可用，终端使用标准渲染器'); });
  socket.binaryType = 'arraybuffer';
  function resize({cols, rows}) {
    if (current() && socket.readyState === 1) {
      socket.send(JSON.stringify({creance:'resize', cols, rows}));
    }
  }
  terminal.onResize(resize);
  socket.onopen = () => {
    if (!current()) return;
    // The window may have changed size during the handshake.
    if (terminal.cols !== dims.cols || terminal.rows !== dims.rows) resize(terminal);
    log(a.name + ' 终端已连接（guest 内）');
  };
  socket.onmessage = e => {
    if (!current()) return;
    if (e.data instanceof ArrayBuffer) {
      const bytes = new Uint8Array(e.data);
      // ACK only after xterm consumed the bytes; serve uses this credit as
      // real backpressure and stops reading guest stdout when we fall behind.
      terminal.write(bytes, () => {
        if (current() && socket.readyState === 1) {
          socket.send(JSON.stringify({creance:'output-ack', bytes: bytes.byteLength}));
        }
      });
    } else {
      terminal.write(e.data);
    }
  };
  socket.onclose = () => {
    if (!current()) return;
    log(a.name + ' 终端已断开');
    terminal.write('\r\n[连接已关闭]\r\n');
  };
  socket.onerror = () => { if (current()) log(a.name + ' 终端连接失败——环境在运行吗？（creance up）', true); };
  const inputEncoder = new TextEncoder();
  terminal.onData(d => { if (current() && socket.readyState === 1) socket.send(inputEncoder.encode(d)); });
  $('term-card').scrollIntoView({behavior:'smooth'});
}
async function openDesk(a) {
  try {
    log('正在打开桌面通道（guest X 桌面经 noVNC 串流）…');
    const r = await j('/api/desktop/open', {});
    if (r.ok !== true) throw Error('未确认桌面通道已打开');
    $('desk-card').style.display = '';
    $('desk-title').textContent = (a ? a.name : '桌面') + ' · guest 桌面';
    // noVNC 宿主内嵌（STRICT-REVIEW §5.3）：同源 desktop.html，
    // 令牌经 meta 注入，WS 桥接由 serve 完成——不再有转发端口。
    $('desk-frame').src = 'desktop.html';
    $('desk-card').scrollIntoView({behavior:'smooth'});
    log('来宾桌面通道已打开');
  } catch (e) {
    log('桌面通道打开失败，' + e.message, true);
    return;
  }
  if (a?.kind === 'desktop') {
    try {
      const result = await j('/api/agents/launch-desktop', {id: a.id});
      if (result.ok !== true) throw Error('未确认启动');
      log(a.name + ' 启动请求已发送，请在来宾桌面确认窗口');
    } catch (e) {
      log(a.name + ' 启动结果未确认，请先查看来宾桌面。' + e.message, true);
    }
  }
}
async function closeDesk() {
  if (pendingAgents.has(sharedDesktop)) {
    log('来宾桌面正在处理另一项操作，请稍后再试');
    return;
  }
  if (!window.confirm('所有应用共用这张来宾桌面。结束会话会关闭所有窗口，未保存的工作可能丢失。确认已保存并结束吗？')) return;
  pendingAgents.add(sharedDesktop);
  try {
    const result = await j('/api/desktop/close', {});
    if (result.ok !== true) throw Error('未确认关闭');
    $('desk-frame').src = 'about:blank';
    $('desk-card').style.display = 'none';
    log('来宾桌面会话已结束');
  } catch (e) {
    log('未确认关闭来宾桌面，请先检查窗口。' + e.message, true);
  } finally {
    pendingAgents.delete(sharedDesktop);
  }
}
function closeTerm() {
  const previous = activeTerminal;
  activeTerminal = null;
  if (previous) {
    try { previous.socket.close(); } catch (_) {}
    previous.terminal.dispose();
  }
  $('term-card').style.display = 'none';
}
window.addEventListener('resize', () => activeTerminal?.fit.fit());
/* 首期向导：无状态驱动——store 无节点=首配，已应用节点=完成永不再现。
   三屏：①导入订阅（主机下载勾选随行）②选择节点 ③启动核心+出口检查 */
let wizStep = 0;
function wizardShouldShow(status, nodes) {
  return !status.onboarding_complete && status.store_state === 'empty'
    && nodes.length === 0 && !status.applied && !sessionStorage.getItem('wiz-dismissed');
}
function openWizard() {
  wizStep = 1;
  renderWizard();
  $('wizard').style.display = 'flex';
}
function closeWizard() {
  sessionStorage.setItem('wiz-dismissed', '1');
  $('wizard').style.display = 'none';
}
function renderWizard() {
  ['ws1','ws2','ws3'].forEach((id, i) => $(id).classList.toggle('on', i < wizStep));
  $('wiz-err').textContent = '';
  const b = $('wiz-body');
  if (wizStep === 1) {
    $('wiz-title').textContent = '第 1 步 · 导入订阅';
    $('wiz-sub').textContent = '粘贴你的订阅链接。首次配置还没有代理，勾选主机下载。';
    b.innerHTML = `<label>订阅 URL</label>
      <input id="wiz-url" placeholder="https://…" spellcheck="false">
      <label class="ck"><input type="checkbox" id="wiz-hostdl" checked> 通过主机网络下载（首次配置推荐）</label>
      <div class="hint">也可以关闭向导，用右侧粘贴/迁移方式导入。</div>`;
    $('wiz-next').textContent = '导入并继续';
  } else if (wizStep === 2) {
    $('wiz-title').textContent = '第 2 步 · 选择出口节点';
    $('wiz-sub').textContent = '点击一个节点作为出口。';
    b.innerHTML = '<div class="nodes" id="wiz-nodes" style="max-height:200px"></div>';
    const list = $('wiz-nodes');
    j('/api/nodes').then(nodes => {
      list.innerHTML = nodes.length ? nodes.map(n =>
        `<div class="node" data-id="${esc(n.id)}"><span class="n">${esc(n.name)}</span><span class="t">${esc(n.type)}</span></div>`).join('')
        : '<div class="empty">没有节点——返回上一步导入</div>';
    }).catch(e => {
      if (list.isConnected) $('wiz-err').textContent = '读取节点失败：' + e.message;
    });
    $('wiz-next').textContent = '下一步';
  } else {
    $('wiz-title').textContent = '第 3 步 · 启动核心';
    $('wiz-sub').textContent = '启动代理核心让出口生效，然后验证连通。';
    b.innerHTML = '<div class="hint">启动后可随时在状态卡做出口检查。向导完成后不再出现。</div>';
    $('wiz-next').textContent = '启动核心并完成';
  }
}
document.addEventListener('click', e => {
  const row = e.target.closest('#wiz-nodes .node');
  if (!row) return;
  document.querySelectorAll('#wiz-nodes .node').forEach(n => n.classList.remove('sel'));
  row.classList.add('sel');
});
async function wizNext() {
  $('wiz-err').textContent = '';
  const btn = $('wiz-next');
  btn.disabled = true;
  try {
    if (wizStep === 1) {
      const url = $('wiz-url').value.trim();
      if (!url) { $('wiz-err').textContent = '请粘贴订阅链接（或点"稍后再说"用其他方式导入）'; btn.disabled = false; return; }
      await j('/api/proxy/import', {name: '我的订阅', url, host_download: $('wiz-hostdl').checked});
      log('向导：订阅导入成功');
      wizStep = 2;
      renderWizard();
    } else if (wizStep === 2) {
      const chosen = document.querySelector('#wiz-nodes .node.sel');
      if (!chosen) { $('wiz-err').textContent = '请先点击选择一个节点'; btn.disabled = false; return; }
      await j('/api/proxy/select', {node: chosen.dataset.id});
      log('向导：出口节点已选择');
      wizStep = 3;
      renderWizard();
    } else {
      await j('/api/proxy/start', {});
      log('向导：核心已启动——初始配置完成');
      closeWizard();
      refresh();
    }
  } catch (e) {
    $('wiz-err').textContent = e.message;
  }
  btn.disabled = false;
}
void readHistory();
refreshAgents();
refresh(); setInterval(refresh, 5000);

// 管线迁移桥（阶段 0）：ES module 不写全局——index.html 内联 onclick 引用的
// 函数显式挂回 window。壳重写（阶段 1）时随内联处理器一起消亡。
Object.assign(window, {
  act, closeDesk, closeTerm, closeWizard, importPaste, importSub, scanLocal, wizNext,
});
