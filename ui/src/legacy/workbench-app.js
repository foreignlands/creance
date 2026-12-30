import updatesMarkup from '../workbench/updates.html?raw';
import { hostPreview, verifyInstaller } from '../workbench/updates';
import { usagePanel } from '../workbench/usage';
import { adoptCode, hostModel, reviewHostWeight, localCode, localModels, modelRows } from '../workbench/local-models';
import { agentRows, launcherTiles, desktopComponents, confirmDesktop, sourceLabel } from '../workbench/launcher';
import { createWorkbenchRefresh } from '../workbench/refresh';
import { dismissOperation, pendingOperation, submitOperation, recentHistory, reviewOperation } from '../api/operations';
import { readinessText, workbenchCommand } from '../api/status';

const $ = id => document.getElementById(id);
const esc = s => String(s).replace(/[&<>"']/g, c =>
  ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
let noticeTimer;
function log(m, isErr) {
  const notice = $('notice');
  notice.textContent = m;
  notice.classList.toggle('error', !!isErr);
  notice.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { notice.hidden = true; }, isErr ? 8500 : 4500);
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
const stopEnvironment = $('btn-stop-environment');
stopEnvironment.onclick = () => {
  if (acting || stopEnvironment.hidden || stopEnvironment.disabled || needsRecheck) return;
  if (pendingAgents.size) {
    $('status-err').textContent = '请等待正在进行的 Agent 操作结束后再停止环境。';
    return;
  }
  if (window.confirm('停止环境会断开终端和桌面，关闭虚拟机与代理核心。未保存的工作可能丢失，磁盘和配置会保留。确认已保存并停止吗？')) {
    return runWorkbench('stop');
  }
};
nextAction.onclick = () => runWorkbench(workbenchCommand(recommendation?.id));
async function runWorkbench(command) {
  if (acting || !command || nextAction.disabled) return;
  acting = true;
  nextAction.disabled = true;
  ++historyTurn;
  $('status-err').textContent = '';
  try {
    if (needsRecheck && pendingOperation()) {
      await readHistory();
    } else if (command === 'check') {
      await act(nextAction, '/api/check', '出口检查通过，请核对当前网络状态');
      return;
    } else if (command === 'up' || command === 'security-check' || command === 'stop') {
      const failure = await submitOperation(command, { signal: new AbortController().signal });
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
}
function renderRecommendation(action) {
  // Background polling must not turn a manual recheck back into a write.
  const next = needsRecheck ? { id: 'refresh_status', label: '重新检查' } : action;
  recommendation = workbenchCommand(next?.id) ? next : null;
  nextAction.hidden = !recommendation;
  $('view-environment').textContent = recommendation?.label ? '前往' + recommendation.label + ' ›' : '查看环境 ›';
  nextAction.textContent = recommendation?.id === 'run_security_check' ? '运行安全检查' : recommendation?.label || '';
  viewCurrent.hidden = !needsRecheck || !pendingOperation();
}
function renderReadiness(readiness) {
  const {title, desc, reminders, action} = readinessText(readiness);
  $('app-state').textContent = title;
  $('readiness-label').textContent = title;
  $('readiness-reason').textContent = desc === title ? '' : desc;
  renderRecommendation(action);
  const rows = Array.isArray(readiness?.rows) ? readiness.rows.filter(row => row && typeof row.evidence === 'string') : [];
  $('readiness-rows').innerHTML = rows.map(row =>
    `<div class="row"><span class="k">${esc(readinessRowLabels[row.id] || row.id)}</span><span class="v">${esc(readinessStateLabels[row.state] || '未知')} · ${esc(row.evidence)}</span></div>`
  ).join('') + reminders.map(text => `<p class="hint">${esc(text)}</p>`).join('');
}

const refresh = createWorkbenchRefresh({
  status(s) {
    stopEnvironment.hidden = s?.vm_state !== 'running' || needsRecheck;
    observeGuest(s);
    if (!s) {
      $('live').classList.add('off');
      $('live').textContent = '暂无法读取状态';
      for (const field of statusFields) $(`st-${field}`).textContent = '—';
      renderReadiness(null);
      $('node-list').textContent = '等待状态恢复后读取节点列表';
      return;
    }
    if (s.vm_state === 'stopped' && !pendingAgents.has(sharedDesktop) && $('desk-card').style.display !== 'none') forgetDesktop();
    renderReadiness(s.readiness);
    if (!$('network-page').hidden) $('node-list').textContent = '正在读取节点列表…';
    $('live').classList.remove('off');
    $('live').textContent = '控制服务在线';
    $('st-instance').textContent = s.instance || '—';
    const storeUnknown = s.store_state === 'unknown';
    $('st-applied').innerHTML = storeUnknown ? dot('none','未知') : s.applied ? dot('ok','已应用') : dot('warn','未确认应用');
    $('st-core').innerHTML = s.core_state === 'running' ? dot('ok','运行中') : dot('none','未知');
    $('st-route').textContent = storeUnknown ? '未知' : (s.route || []).join(' → ') || '—';
    $('st-nodes').textContent = storeUnknown ? '未知' : s.nodes;
    $('st-tz').textContent = [s.timezone, s.locale].filter(Boolean).join(' · ') || '—';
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
  wantsNodes: () => !$('network-page').hidden,
  nodes(s, nodes) {
    if (nodes === null) {
      $('node-list').innerHTML = '<div class="empty">暂无法读取节点列表</div>';
      return;
    }
    $('node-list').innerHTML = nodes.length ? nodes.map(n =>
      `<div class="node ${n.id === s.selected ? 'sel' : ''}" data-id="${esc(n.id)}">
        <span class="n">${esc(n.name)}</span>
        ${n.id === s.selected ? '<span class="pill ok cur">当前</span>' : ''}
        <span class="t">${esc(n.type)} · ${esc(n.source)}</span></div>`).join('')
      : '<div class="empty">暂无节点 — 先在上方导入订阅</div>';
  },
});
function busy(btn, on) {
  document.querySelectorAll('#proxy-cards button').forEach(b => b.disabled = on || (b === nextAction && acting));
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
    msg += '\n→ 确认链接复制完整；或用「粘贴或文件」直接导入内容。';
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
    if (path === '/api/check' && r?.ok !== true) throw Error('未确认出口检查结果，请核对当前状态。');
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
let agentsCache = [];
// Page-local history contains only catalogue IDs, never a command or MCP grants.
let recentApps = [];
function rememberApp(app) {
  if (!app || app.id === 'terminal') return;
  recentApps = [app.id, ...recentApps.filter(id => id !== app.id)].slice(0, 2);
  renderTiles();
}
const appSearch = $('app-search');
let listView = false;
function filterApps() {
  const query = appSearch.value.trim().toLowerCase();
  $('shortcuts').hidden = listView || !!query;
  const counts = { desktop: 0, cli: 0 };
  for (const app of agentsCache) {
    if (app.id === 'terminal') continue;
    const row = $('entry-' + app.id);
    if (!row) continue;
    row.hidden = !!query && !app.name.toLowerCase().includes(query) && !app.id.toLowerCase().includes(query);
    if (!row.hidden) counts[app.kind === 'cli' ? 'cli' : 'desktop']++;
  }
  for (const [kind, count] of Object.entries(counts)) {
    const group = $('apps-' + kind);
    if (!group) continue;
    group.hidden = !count;
    $('count-' + kind).textContent = String(count);
  }
  const total = counts.desktop + counts.cli;
  $('search-result').textContent = !query ? '' : total ? `找到 ${total} 个应用` : '没有找到匹配的应用';
}
appSearch.addEventListener('input', filterApps);
function setListView(compact) {
  listView = compact;
  $('agent-list').setAttribute('data-view', compact ? 'list' : 'launcher');
  filterApps();
  $('view-launcher').setAttribute('aria-pressed', String(!compact));
  $('view-list').setAttribute('aria-pressed', String(compact));
}
$('view-list').onclick = () => setListView(true);
$('view-launcher').onclick = () => setListView(false);
const pendingAgents = new Set();
// Desktop applications and the browser share one X session.
const sharedDesktop = Symbol('desktop');
let guest, inventory, viewerInstance;
let guestTurn = 0;

const modelRequest = Symbol('local-models');
const modelPanel = $('models-controls');
let models;
function setModelsBusy(busy) {
  if (busy) pendingAgents.add(modelRequest);
  else pendingAgents.delete(modelRequest);
  modelPanel.disabled = $('code-controls').disabled = busy;
}
function showModels(data, message = '', failed = false) {
  models = data;
  const selected = data?.models.find(m => m.id === data.selected);
  $('models-current').textContent = selected?.name || (data ? '使用原配置' : guest == null ? '启动环境后可用' : '按需下载');
  $('models-runtime').textContent = !data ? '' : data.runtime ? 'Ollama 已安装'
    : data.runtime_cached_mib ? `Ollama 已缓存 ${data.runtime_cached_mib} MiB` : '下载时会安装 Ollama';
  $('models-list').innerHTML = data ? modelRows(data, esc) : '';
  $('models-message').textContent = message;
  $('models-message').classList.toggle('failed', failed);
  $('models-launch').hidden = $('models-restore').hidden = !selected && !failed;
  $('models-cli').disabled = $('models-desktop').disabled = !selected?.installed || !data.runtime;
}
async function updateModels(action, id = '') {
  if (guest == null || pendingAgents.has(modelRequest)) return;
  const model = models?.models.find(m => m.id === id);
  if (action !== 'status') {
    if (pendingAgents.has(sharedDesktop) || pendingAgents.has('opencode')) {
      log('请等待应用操作结束后再管理模型。');
      return;
    }
    if (id && !model) return;
    if (action === 'install') {
      const runtime = models.runtime ? '' : '还需下载 Ollama 运行时（约 1.8 GB）。';
      const request = model.installed ? `为 ${model.name} 安装 Ollama？` : `在来宾中下载 ${model.name}（${model.size}）？`;
      if (!window.confirm(`${request}\n\n${runtime}请先确认网络已放行。下载完成后可自行切换。`)) return;
    }
  }
  const turn = guestTurn;
  setModelsBusy(true);
  $('models-current').textContent = action === 'status' ? '正在检查…' : action === 'install' ? '正在下载…' : '正在切换…';
  $('models-message').classList.remove('failed');
  $('models-message').textContent = action === 'install' ? `正在准备 ${model.name}，大文件下载时间取决于网速…`
    : action === 'select' && model ? `正在加载 ${model.name}…` : '';
  let polling = false;
  let progress = action === 'install' && setInterval(async () => {
    if (turn !== guestTurn) { clearInterval(progress); return; }
    if (polling || modelPanel.hidden) return;
    polling = true;
    try {
      const state = await localModels('status');
      if (!progress || turn !== guestTurn) return;
      $('models-message').textContent = state.runtime
        ? `正在下载或校验 ${model.name}…`
        : `正在准备 Ollama · 已缓存 ${state.runtime_cached_mib} MiB`;
    } catch { /* Only the install receipt can confirm completion. */ }
    finally { polling = false; }
  }, 12000);
  try {
    const result = await localModels(action, id);
    if (turn !== guestTurn) return;
    const message = action === 'status' ? '' : action === 'install' ? `${model.name} 已安装。`
      : model ? `已选择 ${model.name}，请重新打开 OpenCode。` : '已恢复原配置，模型和会话均已保留。';
    showModels(result, message);
    if (message) log(message);
  } catch (e) {
    if (turn !== guestTurn) return;
    showModels(null, e.message, true);
    $('models-current').textContent = '待核对';
    log('本地模型 · ' + e.message, true);
  } finally {
    if (progress) clearInterval(progress);
    progress = null;
    if (turn === guestTurn) setModelsBusy(false);
  }
}
$('models-toggle').onclick = () => {
  if (guest == null) return;
  modelPanel.hidden = !modelPanel.hidden;
  $('models-toggle').setAttribute('aria-expanded', String(!modelPanel.hidden));
  if (!modelPanel.hidden) return updateModels('status');
};
$('models-refresh').onclick = () => updateModels('status');
$('models-list').addEventListener('click', event => {
  const id = event.target.closest('button[data-model]')?.dataset.model;
  const model = models?.models.find(m => m.id === id);
  if (model) return updateModels(model.installed && models.runtime ? 'select' : 'install', id);
});
$('models-restore').onclick = () => !$('models-restore').hidden && updateModels('select');
$('models-cli').onclick = () => models?.selected && activate('opencode');
$('models-desktop').onclick = () => models?.selected && activate('opencode-desktop');


// Host preparation works before the guest starts. It never polls or joins guest operations.
const hostCheck = $('host-check');
const hostInstall = $('host-install');
const hostNote = $('host-note');
const hostVerify = $('host-verify');
const hostReview = $('host-review');
const hostLoopback = $('host-loopback');
const hostPort = $('host-port');
function showPortError(message) {
  $('host-port-error').textContent = message;
  hostPort.setAttribute('aria-invalid', String(!!message));
}
hostPort.addEventListener('input', () => showPortError(''));
hostLoopback.addEventListener('change', () => {
  showPortError('');
  $('host-port-label').hidden = !hostLoopback.checked;
  if (hostLoopback.checked) hostPort.focus();
});
let hostRevision = 0;
function showHost(data) {
  $('host-memory').textContent = data.total_mib
    ? `可用显存 ${data.free_mib} / ${data.total_mib} MiB` : '未检测到可用显卡';
  $('host-runtime').textContent = 'Ollama 运行时 · ' + (data.runtime ? '已找到' : '未找到');
  $('host-weight').textContent = 'Qwen2.5 7B · ' + (data.weight ? '已找到，文件大小匹配' : '未找到');
  hostVerify.hidden = data.busy;
  $('host-route').hidden = hostInstall.hidden = !data.total_mib || data.busy || (data.runtime && data.weight);
  hostNote.classList.remove('failed');
  hostNote.textContent = [
    data.busy ? '主机正在准备组件，可点击「检查主机」刷新。' : '',
    data.cached_mib ? `已缓存 ${data.cached_mib} MiB。` : '',
    data.recommendation,
  ].filter(Boolean).join(' ');
}
async function updateHost(install) {
  if (hostCheck.disabled) return;
  let request;
  if (install) {
    if (hostInstall.disabled || hostInstall.hidden) return;
    const via = hostLoopback.checked;
    const port = hostPort.value.trim();
    if (via && (!/^[1-9][0-9]{0,4}$/.test(port) || Number(port) > 65535)) {
      showPortError('请输入 1 到 65535 之间的 HTTP 代理端口。');
      hostPort.focus();
      return;
    }
    showPortError('');
    request = via ? { route: 'loopback', port: Number(port) } : { route: 'direct' };
    const route = via ? '本机 HTTP 代理 127.0.0.1:' + port : '直接连接';
    if (!window.confirm('通过主机网络下载缺少的组件？\n本次使用' + route + '，不经过来宾。\n\nOllama 运行时约 1.76 GB，Qwen2.5 7B 权重约 4.68 GB。文件保存在 ~/.local/share/creance/gpu，现有安装和模型会保留。')) return;
  }
  if (install) hostLoopback.disabled = hostPort.disabled = true;
  hostVerify.hidden = true;
  hostReview.textContent = '';
  hostReview.classList.remove('failed');
  const revision = hostRevision;
  const button = install ? hostInstall : hostCheck;
  button.disabled = true;
  hostNote.classList.remove('failed');
  hostNote.textContent = install ? '正在准备主机组件，点击「检查主机」可查看下载进度。' : '正在检查主机显存和本地文件…';
  try {
    const data = await hostModel(request);
    if (revision === hostRevision) showHost(data);
  } catch (e) {
    if (revision !== hostRevision) return;
    $('host-route').hidden = hostInstall.hidden = true;
    $('host-memory').textContent = $('host-runtime').textContent = $('host-weight').textContent = '';
    hostNote.classList.add('failed');
    hostNote.textContent = `${e.message} 请重新检查主机状态。`;
  } finally {
    button.disabled = false;
    // An outstanding status read must never replace the final install receipt.
    if (install) {
      hostLoopback.disabled = hostPort.disabled = false;
      ++hostRevision;
    }
  }
}
hostVerify.onclick = async () => {
  if (hostVerify.hidden || hostVerify.disabled || hostCheck.disabled || hostInstall.disabled) return;
  hostVerify.disabled = hostCheck.disabled = hostInstall.disabled = true;
  hostReview.classList.remove('failed');
  hostReview.textContent = '正在只读复核 Creance 私有权重，不会下载或修改文件…';
  try {
    const {state, text} = await reviewHostWeight();
    hostReview.textContent = text;
    if (state === 'mismatch') hostReview.classList.add('failed');
  } catch (e) {
    hostReview.classList.add('failed');
    hostReview.textContent = e.message;
  } finally {
    hostVerify.disabled = hostCheck.disabled = hostInstall.disabled = false;
  }
};
hostCheck.onclick = () => updateHost(false);
hostInstall.onclick = () => updateHost(true);

function previewCode(receipt, instance, turn) {
  const list = $('code-changes');
  for (const {name, diff, sha256} of receipt.changes) {
    const row = document.createElement('section');
    const title = document.createElement('h3');
    title.textContent = name;
    const preview = document.createElement('pre');
    preview.tabIndex = 0;
    preview.setAttribute('aria-label', name + ' 修改预览');
    preview.textContent = diff;
    const accept = document.createElement('button');
    accept.type = 'button';
    accept.className = 'ghost';
    accept.textContent = '采纳为新副本';
    accept.setAttribute('aria-label', '采纳为新副本 ' + name);
    const message = document.createElement('p');
    message.setAttribute('role', 'status');
    accept.onclick = async () => {
      if (accept.disabled || turn !== guestTurn || pendingAgents.has(modelRequest)) return;
      if (!window.confirm(`在「${instance}」中采纳 ${name}？\n\n将预览的版本另存到来宾 ~/Creance，不覆盖原件，也不会运行代码。`)) return;
      if (turn !== guestTurn) return;
      accept.disabled = true;
      setModelsBusy(true);
      message.textContent = '正在核对预览版本…';
      try {
        const file = await adoptCode({instance, folder:receipt.folder, name, sha256});
        if (turn === guestTurn) message.textContent = `已另存为 ${file}`;
      } catch (e) {
        if (turn !== guestTurn) return;
        message.classList.add('failed');
        message.textContent = e.message;
      } finally {
        if (turn === guestTurn) setModelsBusy(false);
      }
    };
    row.append(title, preview, accept, message);
    list.append(row);
  }
}

$('code-run').onclick = async () => {
  if (guest == null || pendingAgents.has(modelRequest)) return;
  const result = $('code-result');
  const instance = guest;
  const turn = guestTurn;
  if (typeof instance !== 'string' || !instance.trim()) {
    result.classList.add('failed');
    result.textContent = '尚未确认来宾实例，请检查环境状态。';
    return;
  }
  const files = $('code-files').value.split('\n').map(name => name.trim()).filter(Boolean);
  const task = $('code-task').value.trim();
  if (!task || pendingAgents.has('opencode')) {
    result.classList.add('failed');
    result.textContent = task ? '请等待 OpenCode CLI 操作结束。' : '请填写编程任务。';
    if (!task) $('code-task').focus();
    return;
  }
  const source = files.length ? '在来宾中编辑以下文件的副本\n' + files.map(name => '~/Creance/' + name).join('\n')
    : '在来宾中新建 solution.py 副本';
  if (!window.confirm(`授权「${instance}」本次使用 GPU 编程？\n\n任务和代码将通过 SSH 交给 Linux 主机，使用 Ollama、Qwen2.5 7B 和 NVIDIA GPU 推理。\n\nOpenCode CLI ${source}`)) return;
  if (turn !== guestTurn) return;
  setModelsBusy(true);
  $('code-changes').replaceChildren();
  result.classList.remove('failed');
  result.textContent = '正在准备本地模型并生成副本…';
  try {
    const receipt = await localCode({instance, files, task});
    if (turn !== guestTurn) return;
    result.textContent = `已生成 ${receipt.folder} · 显存 ${receipt.gpu_mib} MiB · 已确认 ${receipt.edits} 次修改。未运行测试，请检查完整文件后再采纳。`;
    previewCode(receipt, instance, turn);
  } catch (e) {
    if (turn !== guestTurn) return;
    result.classList.add('failed');
    result.textContent = e.message;
  } finally {
    if (turn === guestTurn) {
      $('code-task').value = '';
      setModelsBusy(false);
    }
  }
};

function appStatus(a) {
  return inventory?.apps.find(app => app.id === a.id);
}
function mayUpdate(a) {
  if (a.kind === 'cli') return a.updatable;
  const app = appStatus(a);
  return a.kind === 'desktop' && app?.installed && app.source === 'managed' && app.updatable;
}
function renderTiles() {
  $('shortcuts').innerHTML = launcherTiles(agentsCache, recentApps, esc);
  for (const a of agentsCache) {
    if (!$('pick-' + a.id)) continue;
    $('hint-' + a.id).textContent = sourceLabel(appStatus(a)) || (recentApps.includes(a.id) ? '本次已使用' : '按需下载');
    $('pick-' + a.id).textContent = $('run-' + a.id)?.textContent || '打开';
  }
}
function installerMissing(a) {
  return a.kind === 'desktop' && a.installable && inventory?.installer === 'unavailable';
}
function renderApp(a, installed) {
  const canInstall = a.installable && !installerMissing(a);
  const label = installed === false ? (canInstall ? '安装' : '检查') : '打开';
  const badge = $('ast-' + a.id);
  badge.textContent = installed ? '已装' : '';
  if (installed) badge.classList.add('inst');
  else badge.classList.remove('inst');
  $('run-' + a.id).textContent = label;
  $('run-' + a.id).setAttribute('aria-label', label + ' ' + a.name);
  if ($('pick-' + a.id)) $('pick-' + a.id).textContent = label;
  $('source-' + a.id).textContent = sourceLabel(appStatus(a));
  $('update-' + a.id).hidden = !mayUpdate(a);
}
function renderInventory() {
  renderService();
  for (const a of agentsCache) {
    if (a.kind === 'desktop') renderApp(a, appStatus(a)?.installed);
  }
  renderTiles();
}
function observeGuest(status) {
  const current = status?.vm_state === 'running' ? (status.instance || '') : null;
  if (current === guest) return;
  // A temporary unknown state keeps the frame, but never retargets it.
  if (viewerInstance && current && viewerInstance !== current) forgetDesktop();
  guest = current;
  ++guestTurn;
  $('verify-result').hidden = true;
  $('verify-result').textContent = '';
  setModelsBusy(false);
  modelPanel.hidden = true;
  $('code-controls').hidden = guest === null;
  $('code-empty').hidden = guest !== null;
  $('code-files').value = '';
  $('code-changes').replaceChildren();
  $('code-task').value = '';
  $('code-result').textContent = '';
  $('models-toggle').disabled = guest === null;
  $('models-toggle').setAttribute('aria-expanded', 'false');
  showModels(null);
  inventory = null;
  renderService();
  $('guest-components').hidden = guest === null;
  $('component-check').disabled = guest === null;
  $('component-update').hidden = true;
  $('component-state').textContent = '待检查';
  $('component-detail').textContent = '';
  $('installer-detail').textContent = '';
  $('desktop-resume').hidden = true;
  recentApps = [];
  for (const a of agentsCache) {
    if (a.id === 'terminal') continue;
    $('result-' + a.id).textContent = '';
    renderApp(a);
  }
  renderTiles();
  if (guest !== null && !pendingAgents.has(sharedDesktop)) void checkComponents();
}
function canUpdateComponents() {
  return inventory?.can_update && inventory.revision;
}
// A guest can change while a desktop request holds the shared lock. Run the
// deferred read now, after releasing the lock, never replay the old action.
function releaseDesktop(turn, recheck = false) {
  pendingAgents.delete(sharedDesktop);
  renderService();
  if (guest != null && (recheck || turn !== guestTurn)) return checkComponents();
}
async function checkComponents(updating = false) {
  if (guest == null) return;
  if (pendingAgents.has(sharedDesktop)) {
    log('来宾桌面正在处理另一项操作，请稍后再试');
    return;
  }
  if (updating && (!canUpdateComponents() ||
    !window.confirm('确认更新来宾显示组件？当前桌面会继续运行，更新仅对新连接生效。'))) return;
  const turn = guestTurn;
  pendingAgents.add(sharedDesktop);
  $('component-check').disabled = true;
  $('component-update').disabled = true;
  $('component-state').classList.remove('current', 'failed');
  $('component-state').textContent = updating ? '正在更新…' : '正在检查…';
  $('component-detail').textContent = '';
  $('installer-detail').textContent = '';
  $('desktop-resume').hidden = true;
  try {
    const {data, label, installer} = await desktopComponents(updating ? {revision:inventory.revision} : undefined);
    if (turn !== guestTurn) return;
    inventory = data;
    $('component-state').textContent = label;
    $('component-state').classList.toggle('current', data.display === 'current');
    $('component-detail').textContent = data.message + (data.desktop_open === null ? ' 无法确认已有桌面，请重新检查。' : '');
    $('installer-detail').textContent = installer;
    $('desktop-resume').hidden = data.desktop_open !== true || !['current','outdated'].includes(data.display)
      || $('desk-card').style.display !== 'none';
    if (updating) log(data.message);
  } catch (e) {
    if (turn !== guestTurn) return;
    inventory = null;
    $('component-state').classList.add('failed');
    $('component-state').textContent = updating ? '更新未确认' : '检查失败';
    $('component-detail').textContent = e.message;
    log('来宾显示组件 · ' + e.message, true);
  } finally {
    $('component-check').disabled = guest === null;
    $('component-update').disabled = false;
    $('component-update').hidden = !canUpdateComponents();
    if (turn === guestTurn) renderInventory();
    await releaseDesktop(turn);
  }
}
$('component-check').onclick = () => checkComponents();
$('component-update').onclick = () => checkComponents(true);
async function refreshAgents() {
  try {
    agentsCache = await j('/api/agents');
    $('agent-list').innerHTML = agentRows(agentsCache, esc);
    filterApps();
    renderInventory();
  } catch (e) { $('agent-list').textContent = '无法读取应用列表，请刷新工作台。'; }
}
async function selectApp(event) {
  const button = event.target.closest('button[data-id]');
  if (button) await activate(button.dataset.id, !!button.dataset.update);
}
$('agent-list').addEventListener('click', selectApp);
$('shortcuts').addEventListener('click', selectApp);
async function activate(id, updating = false, magpie = false) {
  if ((id === 'opencode' || id === 'opencode-desktop') && pendingAgents.has(modelRequest)) {
    log('本地模型正在处理中，请稍后打开 OpenCode。');
    return;
  }
  const a = agentsCache.find(x => x.id === id);
  if (!a) {
    log('应用列表尚未就绪，请稍后重试。', true);
    return;
  }
  const row = id === 'terminal' ? $('nav-terminal') : $('entry-' + id);
  const key = a.kind === 'cli' ? a.id : sharedDesktop;
  if (pendingAgents.has(key)) {
    if (key === sharedDesktop) log('来宾桌面正在处理另一项操作，请稍后再试');
    return;
  }
  if (updating && !mayUpdate(a)) return;
  if (activeTerminal?.agentId === a.id && terminalInUse()) {
    if (updating) {
      log(a.name + ' 正在终端中运行，请先结束会话再更新。', true);
      return;
    }
    if (activeTerminal.magpie === magpie) {
      showPage('terminal');
      return;
    }
  }
  pendingAgents.add(key);
  row.classList.add('busy');
  const turn = guestTurn;
  const requestedInstall = a.installable && appStatus(a)?.installed === false;
  let changed = false;
  try {
    if (id !== 'terminal') appMessage(a, '');
    const {installed} = await j('/api/agents/detect', {id});
    if (turn !== guestTurn) return;
    if (typeof installed !== 'boolean') throw Error('无法确认安装状态，请重新检查');
    if (id === 'terminal') {
      if (!installed) throw Error('无法打开来宾 Bash。');
      return await openTerm(a, false);
    }
    if (!installed && appStatus(a)?.installed) inventory.apps = inventory.apps.filter(app => app.id !== id);
    renderApp(a, installed);
    if (!installed) {
      if (updating || magpie) {
        appMessage(a, '尚未安装，请先前往应用安装。', true);
        return;
      }
      if (installerMissing(a)) {
        appMessage(a, '桌面安装服务不可用，请先重新检查来宾组件。已有应用和终端不受影响。', true);
        return;
      }
      if (!a.installable) {
        appMessage(a, a.kind === 'web' ? '桌面通道不可用，请检查来宾显示组件。' : '需在来宾中预装或手工安装。' + a.note, true);
        return;
      }
      if (!window.confirm(`要在来宾中安装 ${a.name} 吗？\n\n${a.note || ''}\n\n完成后可选择打开。`)) return;
      changed = true;
      appMessage(a, a.kind === 'desktop' ? '正在来宾中下载并验证…' : '正在来宾中安装，可能需要几分钟…');
      const result = await j('/api/agents/install', {id});
      if (turn !== guestTurn) return;
      if (result.ok !== true) throw Error('尚未确认安装结果，请重新检查');
      renderApp(a, true);
      appMessage(a, '安装完成，可以打开了。');
    } else if (updating) {
      const instructions = a.kind === 'desktop' ? '请先保存工作并结束共享桌面会话。' : '请先保存工作并退出应用。';
      if (!window.confirm(`${instructions}\n\n确认检查并更新 ${a.name} 吗？`)) return;
      changed = true;
      appMessage(a, '正在检查并更新…');
      const result = await j('/api/agents/update', {id});
      if (turn !== guestTurn) return;
      if (result.ok !== true || typeof result.before !== 'string' || typeof result.after !== 'string' || typeof result.changed !== 'boolean') {
        throw Error('尚未确认更新结果，请重新检查');
      }
      appMessage(a, result.changed ? '版本变化：' + result.before + ' → ' + result.after : '更新检查完成，版本未变：' + result.after);
    } else if (requestedInstall) {
      appMessage(a, '检测到已安装，可以打开了。');
      changed = true;
    } else if (a.kind === 'cli') {
      await openTerm(a, magpie);
    } else {
      await openDesk(a);
    }
  } catch (error) {
    if (turn !== guestTurn) return;
    if (id === 'terminal') return log(a.name + ': ' + error.message, true);
    appMessage(a, error.message, true);
    if (appStatus(a)) inventory.apps = inventory.apps.filter(app => app.id !== id);
    renderApp(a);
    if (updating && a.kind === 'cli') {
      try {
        const {installed} = await j('/api/agents/detect', {id});
        if (turn === guestTurn && installed === true) renderApp(a, true);
      } catch (_) { /* do not report stale installation state */ }
    }
  } finally {
    row.classList.remove('busy');
    if (key === sharedDesktop) await releaseDesktop(turn, changed);
    else pendingAgents.delete(key);
  }
}
function appMessage(app, message, error = false) {
  const line = $('result-' + app.id);
  line.textContent = message;
  line.classList.toggle('failed', error);
  if (message) log(app.name + ' · ' + message, error);
}
let activeTerminal = null;
function terminalInUse() {
  if (!activeTerminal) return false;
  const state = activeTerminal.socket.readyState;
  return state === WebSocket.CONNECTING || state === WebSocket.OPEN;
}
async function openTerm(a, magpie) {
  const [{Terminal}, {FitAddon}] = await Promise.all([
    import('@xterm/xterm'), import('@xterm/addon-fit'), import('@xterm/xterm/css/xterm.css'),
  ]);
  // The server ends the terminal process when its WebSocket closes.
  if (terminalInUse() && !window.confirm(`切换到「${a.name}」会结束当前终端会话，未保存的工作可能丢失。确认切换吗？`)) return;
  if (activeTerminal) closeTerm();
  $('term-card').style.display = '';
  $('term-title').textContent = (a.id === 'terminal' ? 'Bash' : a.name) + ' · 来宾终端' + (magpie ? ' · Magpie' : '');
  $('btn-shell').hidden = a.id === 'terminal';
  showPage('terminal');
  const style = getComputedStyle(document.documentElement);
  const terminal = new Terminal({cursorBlink:true, fontSize:14, theme:{
    background:style.getPropertyValue('--term-bg').trim(), foreground:style.getPropertyValue('--term-fg').trim(),
  }});
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  terminal.open($('term-box'));
  fit.fit();
  terminal.focus();
  const proto = location.protocol === 'https:' ? 'wss' : 'ws';
  const dims = fit.proposeDimensions() || {cols:80, rows:24};
  const socket = new WebSocket(`${proto}://${location.host}/api/term?agent=${encodeURIComponent(a.id)}${magpie ? '&mcp=magpie' : ''}&cols=${dims.cols}&rows=${dims.rows}&token=${encodeURIComponent(creanceToken())}`);
  activeTerminal = { terminal, socket, fit, agentId: a.id, magpie };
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
    rememberApp(a);
    // The window may have changed size during the handshake.
    if (terminal.cols !== dims.cols || terminal.rows !== dims.rows) resize(terminal);
    log(a.name + ' 终端通道已连接');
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
}
function showDesktopViewer() {
  const existing = $('desk-card').style.display !== 'none';
  $('desktop-resume').hidden = true;
  $('desk-card').style.display = '';
  $('desk-title').textContent = '来宾桌面';
  showPage('desktop');
  viewerInstance = guest;
  if (!existing) $('desk-frame').src = 'desktop.html#instance=' + encodeURIComponent(viewerInstance);
  log(existing ? '正在查看来宾桌面' : '正在连接来宾桌面，等待首帧…');
}

// Re-check the live guest on click. An expired observation must never start
// a replacement desktop, browser, agent or install operation.
$('desktop-resume').onclick = async () => {
  const button = $('desktop-resume');
  if (button.hidden || !guest || pendingAgents.has(sharedDesktop)) return;
  const turn = guestTurn;
  pendingAgents.add(sharedDesktop);
  button.disabled = true;
  try {
    await confirmDesktop(guest);
    if (turn === guestTurn) showDesktopViewer();
  } catch (_) {
    if (turn !== guestTurn) return;
    button.hidden = true;
    $('component-detail').textContent = '未确认原桌面仍在运行。请重新检查，或从侧栏打开来宾桌面。';
  } finally {
    button.disabled = false;
    await releaseDesktop(turn);
  }
};
async function openDesk(a) {
  const turn = guestTurn;
  try {
    if (!guest) throw Error('请先启动环境并确认当前来宾。');
    log('正在连接来宾桌面…');
    const r = await j('/api/desktop/open', {native: !a || a.kind === 'desktop', instance: guest});
    if (turn !== guestTurn) return;
    if (r.ok !== true) throw Error('未确认桌面通道已打开');
    showDesktopViewer();
    if (a?.kind === 'web') rememberApp(a);
  } catch (e) {
    if (turn !== guestTurn) return;
    const message = '桌面通道打开失败，' + e.message;
    if (a) appMessage(a, message, true);
    else log(message, true);
    return;
  }
  if (a?.kind === 'desktop') {
    try {
      const result = await j('/api/agents/launch-desktop', {id: a.id, instance: viewerInstance});
      if (turn !== guestTurn) return;
      if (result.ok !== true) throw Error('未确认启动');
      rememberApp(a);
      appMessage(a, '启动请求已发送，请在来宾桌面确认窗口');
    } catch (e) {
      if (turn === guestTurn) appMessage(a, '启动结果未确认，请先查看来宾桌面。' + e.message, true);
    }
  }
}
// A confirmed VM stop also ends the guest X session. Dropping the local
// viewer never sends a second stop or closes a running guest.
function forgetDesktop() {
  viewerInstance = undefined;
  $('desktop-resume').hidden = true;
  $('desk-frame').src = 'about:blank';
  $('desk-frame').hidden = true;
  $('desk-card').style.display = 'none';
  if (!$('desktop-page').hidden) showPage('apps');
}
async function closeDesk() {
  if (pendingAgents.has(sharedDesktop)) {
    log('来宾桌面正在处理另一项操作，请稍后再试');
    return;
  }
  if (!viewerInstance || viewerInstance !== guest) {
    log('无法确认正在查看的来宾，请重新检查。', true);
    return;
  }
  if (!window.confirm('所有应用共用这张来宾桌面。结束会话会关闭所有窗口，未保存的工作可能丢失。确认已保存并结束吗？')) return;
  const turn = guestTurn;
  pendingAgents.add(sharedDesktop);
  try {
    const result = await j('/api/desktop/close', {instance: viewerInstance});
    if (turn !== guestTurn) return;
    if (result.ok !== true) throw Error('未确认关闭');
    forgetDesktop();
    log('来宾桌面会话已结束');
  } catch (e) {
    if (turn === guestTurn) log('未确认关闭来宾桌面，请先检查窗口。' + e.message, true);
  } finally {
    await releaseDesktop(turn);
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
// Hiding chrome must leave both session DOM trees and their transports intact.
const rail = $('workbench-rail');
function setRailHidden(hidden) {
  rail.hidden = hidden;
  for (const page of ['desktop', 'terminal']) {
    const button = $('focus-' + page);
    button.textContent = hidden ? '显示侧栏' : '收起侧栏';
    button.setAttribute('aria-expanded', String(!hidden));
  }
}
for (const page of ['desktop', 'terminal']) {
  $('focus-' + page).onclick = () => {
    setRailHidden(!rail.hidden);
    if (page === 'terminal') activeTerminal?.fit.fit();
  };
}
// Static markup is bundled locally. All API data is inserted as text.
$('updates-page').innerHTML = updatesMarkup;
async function checkHost() {
  const button = $('check-host');
  if (button.disabled) return;
  button.disabled = true;
  $('host-plan').textContent = '正在检查本地安装记录…';
  try {
    const data = await hostPreview();
    $('running-version').textContent = data.version;
    $('install-channel').textContent = data.channel;
    $('host-plan').textContent = data.detail;
    $('channel-help').textContent = data.help;
  } catch {
    $('running-version').textContent = '';
    $('install-channel').textContent = '版本未确认';
    $('host-plan').textContent = '无法读取本地版本。请重新检查，或重新打开 Creance。';
    $('channel-help').textContent = '请保留原有的安装方式和数据目录。';
  } finally {
    button.disabled = false;
  }
}
function renderService() {
  const apps = $('update-apps');
  apps.replaceChildren();
  for (const item of inventory?.apps || []) {
    if (!item.installed) continue;
    const row = document.createElement('div');
    const version = document.createElement('span');
    version.textContent = sourceLabel(item);
    row.append(agentsCache.find(a => a.id === item.id)?.name || item.id, version);
    apps.append(row);
  }
  apps.hidden = !apps.childElementCount;
  $('service-guide').hidden = !inventory || inventory.installer === 'current';
  $('verify-service').hidden = !guest;
  $('verify-service').disabled = !guest || pendingAgents.has(sharedDesktop);
  $('update-environment').hidden = !!guest;
  $('update-guest-state').textContent = !guest ? '确认环境正在运行后，即可核验服务。'
    : inventory?.installer === 'legacy' ? '检测到旧版。先保留原盘，再按下方步骤升级。'
    : inventory?.installer === 'current' ? '检测到更新组件。核验可确认服务能否实际响应。'
    : '尚未确认服务状态。已有应用可从启动台打开。';
}
$('check-host').onclick = checkHost;
$('verify-service').onclick = async () => {
  if (!guest || pendingAgents.has(sharedDesktop)) return;
  const turn = guestTurn;
  const result = $('verify-result');
  result.hidden = false;
  result.textContent = '正在核对服务文件、出口锁和实际响应…';
  pendingAgents.add(sharedDesktop);
  renderService();
  let state;
  try {
    state = await verifyInstaller(guest);
  } catch (error) {
    if (turn === guestTurn) result.textContent = error.message;
  } finally {
    // An offline upgrade or rollback can keep the same instance name.
    await releaseDesktop(turn, true);
  }
  if (!state || turn !== guestTurn) return;
  result.textContent = inventory?.installer !== state
    ? '服务响应与组件清单无法相互确认。请重新核验，暂时保留原盘。'
    : state === 'current'
      ? '当前版服务已响应。请打开原应用，核对项目和设置。'
      : '旧版服务已响应。此版本支持安装，暂不支持在线更新。';
};
$('service-guide').onclick = () => {
  $('service-steps').open = true;
  showPage('updates');
  $('service-steps').querySelector('summary').focus();
};
$('copy-kit').onclick = async () => {
  try {
    await navigator.clipboard.writeText($('export-kit').textContent);
    $('copy-result').textContent = '已复制';
  } catch {
    $('copy-result').textContent = '请选中上方命令后复制';
  }
};
$('update-environment').onclick = () => showPage('network');
$('review-apps').onclick = () => showPage('apps');

function showPage(page) {
  if (rail.hidden) setRailHidden(false);
  for (const name of ['apps', 'network', 'log', 'desktop', 'terminal', 'usage', 'mcp', 'updates']) {
    const active = page === name;
    $(name + '-page').hidden = !active;
    if (active) $('nav-' + name).setAttribute('aria-current','page');
    else $('nav-' + name).removeAttribute('aria-current');
  }
  const frame = $('desk-frame');
  if (frame.hidden !== (page !== 'desktop')) {
    frame.hidden = page !== 'desktop';
    frame.contentWindow?.dispatchEvent(new Event('creance-pane-change'));
  }
  if (page === 'terminal' && activeTerminal) {
    activeTerminal.fit.fit();
    activeTerminal.terminal.focus();
  }
  if (page === 'network') void refresh();
  if (page === 'updates') { renderService(); void checkHost(); }
}

for (const page of ['apps','log','network','mcp','usage','updates']) {
  $('nav-' + page).onclick = () => showPage(page);
}
$('view-environment').onclick = () => showPage('network');
$('nav-desktop').onclick = async () => {
  if ($('desk-card').style.display !== 'none') return showPage('desktop');
  if (pendingAgents.has(sharedDesktop)) return;
  const turn = guestTurn;
  pendingAgents.add(sharedDesktop);
  try { await openDesk(); } finally { await releaseDesktop(turn); }
};
$('nav-terminal').onclick = () => terminalInUse() ? showPage('terminal') : activate('terminal');
$('btn-shell').onclick = () => activate('terminal');
$('mcp-terminal').onclick = () => activate('terminal');
for (const id of ['codex', 'claude-code']) {
  $('mcp-' + id).onclick = () => activate(id, false, true);
}
$('btn-close-desk').onclick = closeDesk;
$('desk-apps').onclick = () => showPage('apps');
$('btn-close-term').onclick = () => {
  if (terminalInUse() && !window.confirm('结束当前来宾终端会断开正在运行的程序，确认结束吗？')) return;
  if (activeTerminal) closeTerm();
  showPage('apps');
};
$('btn-start').onclick = () => act($('btn-start'), '/api/proxy/start', '核心已启动');
$('btn-stop').onclick = () => act($('btn-stop'), '/api/proxy/stop', '核心已停止');
$('btn-check').onclick = () => act($('btn-check'), '/api/check', '出口链路正常', '核心不可达或出口异常');
$('btn-scan').onclick = () => scanLocal($('btn-scan'));
$('btn-import').onclick = () => importSub($('btn-import'));
$('btn-paste').onclick = () => importPaste($('btn-paste'));
$('btn-file').onclick = () => $('file-pick').click();

$('read-usage').onclick = async () => {
  const button = $('read-usage');
  if (button.disabled) return;
  button.disabled = true;
  const panel = $('usage-results');
  panel.innerHTML = '';
  panel.textContent = '正在读取本机汇总…';
  try {
    const data = await j('/api/magpie/summary', {});
    panel.innerHTML = usagePanel(data, esc);
    button.textContent = '重新读取';
  } catch {
    panel.textContent = '无法读取统计，请检查控制服务后再试。';
  } finally {
    button.disabled = false;
  }
};
window.addEventListener('resize', () => {
  if (!$('terminal-page').hidden) activeTerminal?.fit.fit();
});
void readHistory();
refreshAgents();
if (needsRecheck) showPage('network');
else void refresh();
setInterval(refresh, 5000);
