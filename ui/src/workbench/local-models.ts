import { apiPost } from '../api/client';
import type {
  CodeAdoptRequest, CodeAdoptResponse, HostInstallRequest, HostModelStatus, HostWeightReview, LocalCodeRequest, LocalCodeResponse,
  LocalModelRequest, LocalModelsResponse,
} from '../api/types.gen';

export async function hostModel(install?: HostInstallRequest) {
  const status = install
    ? await apiPost<HostModelStatus, HostInstallRequest>('/api/local-models/host/install', install)
    : await apiPost<HostModelStatus>('/api/local-models/host/status', {});
  if (!status || typeof status.runtime !== 'boolean' || typeof status.weight !== 'boolean'
      || typeof status.busy !== 'boolean' || typeof status.recommendation !== 'string'
      || ![status.free_mib, status.total_mib, status.cached_mib].every(n => Number.isSafeInteger(n) && n >= 0)
      || status.free_mib > status.total_mib) {
    throw Error('未确认主机状态。');
  }
  return status;
}

const weightReviews: Record<HostWeightReview, string> = {
  missing: '未找到 Creance 私有权重。个人 Ollama 模型不在复核范围内。',
  partial: '仅找到下载缓存，尚未生成完整的私有权重。缓存已保留。',
  verified: 'Creance 私有权重与预期的 SHA-256 一致。',
  mismatch: '私有权重大小或 SHA-256 不符。已保留原文件，请核对来源后再使用。',
};

export async function reviewHostWeight() {
  const state = await apiPost<HostWeightReview>('/api/local-models/host/verify', {});
  if (typeof state !== 'string' || !Object.hasOwn(weightReviews, state)) {
    throw Error('无法确认私有权重，请重新检查。');
  }
  return {state, text: weightReviews[state]};
}

export async function localCode(request: LocalCodeRequest) {
  const data = await apiPost<LocalCodeResponse, LocalCodeRequest>('/api/local-models/code', request);
  const proposed = new Set(request.files.length ? request.files : ['solution.py']);
  if (!data || typeof data.folder !== 'string' || !/^~\/Creance\/proposal-[0-9a-f]{24}$/.test(data.folder)
      || !Number.isSafeInteger(data.gpu_mib) || data.gpu_mib <= 0
      || !Number.isSafeInteger(data.edits) || data.edits <= 0
      || !Array.isArray(data.changes) || !data.changes.length
      || data.changes.some(item => !item || !proposed.delete(item.name)
        || typeof item.diff !== 'string' || !item.diff.trim()
        || typeof item.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(item.sha256))) {
    throw Error('未确认编程结果，请先在来宾 ~/Creance 下核对文件。');
  }
  return data;
}

export async function adoptCode(request: CodeAdoptRequest) {
  const data = await apiPost<CodeAdoptResponse, CodeAdoptRequest>('/api/local-models/adopt', request);
  const copy = request.folder.replace('/proposal-', '/accepted-') + '-' + request.name;
  if (data?.file !== copy) {
    throw Error('未确认采纳结果，请先在来宾 ~/Creance 下核对文件。');
  }
  return data.file;
}

export async function localModels(action: 'status' | 'install' | 'select', id = '') {
  const data = action === 'status'
    ? await apiPost<LocalModelsResponse>('/api/local-models/status', {})
    : await apiPost<LocalModelsResponse, LocalModelRequest>('/api/local-models/' + action, {id});
  // An HTTP response alone does not confirm a completed installation or selection.
  if (!data || typeof data.runtime !== 'boolean' || typeof data.selected !== 'string'
      || !Number.isSafeInteger(data.runtime_cached_mib) || data.runtime_cached_mib < 0
      || !Array.isArray(data.models) || !data.models.length
      || data.models.some(m => !m || typeof m.id !== 'string' || !m.id || typeof m.name !== 'string'
        || typeof m.size !== 'string' || typeof m.acceleration !== 'string' || typeof m.installed !== 'boolean')
      || new Set(data.models.map(m => m.id)).size !== data.models.length
      || (data.selected && !data.models.some(m => m.id === data.selected))
      || (action === 'select' && data.selected !== id)
      || (action !== 'status' && id && (!data.runtime || !data.models.some(m => m.id === id && m.installed)))) {
    throw Error('未确认模型状态，请刷新后核对。');
  }
  return data;
}

export function modelRows(data: LocalModelsResponse, esc: (value: string) => string) {
  return data.models.map(model => {
    const selected = model.id === data.selected;
    const label = !model.installed ? '下载' : !data.runtime ? '安装 Ollama' : selected ? '重新加载' : '切换';
    const name = esc(model.name);
    return `<div class="model-row">
      <strong>${name}<small>${esc(model.size)} · ${model.installed ? '已安装 · ' + esc(model.acceleration) : '未安装'}</small></strong>
      ${selected ? '<span class="selected">已选择</span>' : ''}
      <button class="${model.installed && !selected ? '' : 'ghost'}" data-model="${esc(model.id)}" aria-label="${label} ${name}">${label}</button>
    </div>`;
  }).join('');
}
