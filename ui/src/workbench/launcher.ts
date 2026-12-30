import { apiPost, privateGet } from '../api/client';
import type { AgentInfo, DesktopAppStatus, DesktopInstaller, DesktopStatusResponse, DesktopComponentsResponse, DesktopUpdateRequest } from '../api/types.gen';

import aider from './art/aider.png';
import antigravity from './art/antigravity.png';
import browser from './art/browser.svg';
import chatgpt from './art/chatgpt.png';
import claude from './art/claude-desktop.png';
import claudeCode from './art/claude-code.png';
import codex from './art/codex.png';
import copilot from './art/copilot.svg';
import gemini from './art/gemini-cli.png';
import goose from './art/goose.svg';
import kiro from './art/kiro.png';
import opencode from './art/opencode.png';

// All URLs are build-time imports. A guest cannot supply an image URL or markup.
const artwork = new Map([
  ['claude-desktop', claude], ['claude-code', claudeCode],
  ['opencode-desktop', opencode], ['opencode', opencode],
  ['chatgpt', chatgpt], ['codex', codex], ['gemini-cli', gemini],
  ['browser', browser], ['antigravity', antigravity], ['aider', aider],
  ['goose', goose], ['kiro', kiro], ['copilot', copilot],
]);

function appIcon(id: string) {
  const src = artwork.get(id);
  if (!src) return '';
  const surface = [claudeCode, antigravity, goose].includes(src) ? ' plated'
    : [browser, copilot, chatgpt, gemini].includes(src) ? '' : ' square';
  return `<img class="app-mark${surface}" src="${src}" alt="" draggable="false">`;
}

type Escape = (s: string) => string;

const componentLabels = {
  current:'已是最新', outdated:'有更新', missing:'未安装', unavailable:'暂不可用',
};

const installerLabels: Record<DesktopInstaller, string> = {
  current: '',
  legacy: '旧版服务仅支持安装。已有应用仍可打开。请在关机副本上离线升级安装服务。',
  unavailable: '桌面安装服务不可用。已有应用和终端仍可使用。请保留旧环境，重新检查服务。',
};

export async function confirmDesktop(instance: string) {
  const data = await privateGet<DesktopStatusResponse>('/api/desktop/status', AbortSignal.timeout(35000));
  if (!instance || data?.open !== true || data.instance !== instance) {
    throw Error('未确认原桌面仍在运行。');
  }
}

// A successful HTTP status alone does not confirm a completed guest update.
export async function desktopComponents(update?: DesktopUpdateRequest) {
  const data = update
    ? await apiPost<DesktopComponentsResponse, DesktopUpdateRequest>('/api/desktop/components/update', update)
    : await apiPost<DesktopComponentsResponse>('/api/desktop/components', {});
  if (!data || typeof data.display !== 'string' || !Object.hasOwn(componentLabels, data.display)
      || (data.desktop_open !== null && typeof data.desktop_open !== 'boolean')
      || typeof data.installer !== 'string' || !Object.hasOwn(installerLabels, data.installer)
      || typeof data.revision !== 'string' || typeof data.message !== 'string'
      || typeof data.can_update !== 'boolean' || !Array.isArray(data.apps)
      || data.apps.some(app => !app || typeof app.id !== 'string' || typeof app.installed !== 'boolean'
        || !['managed','system','absent'].includes(app.source) || typeof app.updatable !== 'boolean'
        || app.installed === (app.source === 'absent')
        || (app.updatable && (app.source !== 'managed' || data.installer !== 'current' || !app.version))
        || (app.version != null && typeof app.version !== 'string'))
      || (update && (data.display !== 'current' || data.can_update || !data.revision))) {
    throw Error('未确认组件状态，请重新检查。');
  }
  return { data, label:componentLabels[data.display], installer:installerLabels[data.installer] };
}

export function sourceLabel(app?: DesktopAppStatus) {
  if (!app?.installed) return '';
  const source = app.source === 'managed' ? 'Creance 管理' : '来宾系统';
  if (app.source === 'managed' && !app.version) return 'Creance 管理 · 版本未知，保留原版';
  return app.version ? `${source} · ${app.version}` : source;
}

export function launcherTiles(agents: AgentInfo[], recent: string[], esc: Escape) {
  const used = recent.flatMap(id => agents.filter(a => a.id === id && id !== 'terminal'));
  const picks = used.length ? used : agents.filter(a => a.kind === 'desktop' && a.installable).slice(0,2);
  if (!picks.length) return '';
  return `<div class="group-heading"><h2>${used.length ? '最近使用' : '快速启动'}</h2><span>${used.length ? '仅本次工作台' : '安装前会询问'}</span></div>
    <div class="app-picks">${picks.map(a => `<button type="button" data-id="${esc(a.id)}">
      <span class="tile-title">${appIcon(a.id)}<span><strong>${esc(a.name)}</strong>
        <small>${a.kind === 'cli' ? '来宾终端' : '来宾桌面'}</small></span></span>
      <span class="tile-action"><small id="hint-${esc(a.id)}"></small>
        <span><span id="pick-${esc(a.id)}">打开</span> <span aria-hidden="true">↗</span></span>
      </span></button>`).join('')}</div>`;
}

// The registry owns both the short description and any optional detail.
function description(note: string, esc: Escape) {
  if (!note) return '';
  const split = note.indexOf('\n');
  if (split < 0) return `<small>${esc(note)}</small>`;
  return `<details><summary>${esc(note.slice(0,split))}</summary><small>${esc(note.slice(split+1))}</small></details>`;
}

export function agentRows(agents: AgentInfo[], esc: Escape) {
  return (['desktop','cli'] as const).map(kind => {
    const entries = agents.filter(a => kind === 'desktop' ? a.kind === kind || a.kind === 'web' : a.kind === kind && a.id !== 'terminal');
    if (!entries.length) return '';
    return `<section id="apps-${kind}"><div class="group-heading"><h2>${kind === 'desktop' ? '桌面应用' : '命令行助手'}</h2><span id="count-${kind}">${entries.length}</span></div>
      <div class="catalog">${entries.map(a => {
        const id = esc(a.id), name = esc(a.name);
        return `<div class="entry" id="entry-${id}">
          ${appIcon(a.id)}
          <div class="description"><strong>${name}</strong>
            <span id="source-${id}" class="source"></span>${description(a.note, esc)}
            <small id="result-${id}" class="result" role="status"></small>
          </div>
          <span class="st" id="ast-${id}"></span>
          <div class="launch">
            <button id="update-${id}" data-id="${id}" data-update="1" aria-label="检查并更新 ${name}"${a.kind === 'cli' && a.updatable ? '' : ' hidden'}>更新</button>
            <button id="run-${id}" data-id="${id}" aria-label="打开 ${name}">打开</button>
          </div>
        </div>`;
      }).join('')}</div></section>`;
  }).join('');
}
