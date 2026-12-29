import type { MagpieState, MagpieSummaryResponse } from '../api/types.gen';

const status: Record<MagpieState, string> = {
  available: '',
  empty: '暂时没有记录。',
  partial: '部分数据不可用，仅显示可确认的记录。',
  unavailable: '无法读取本机 Magpie。请确认网关正在默认端口运行。',
  unsupported: '无法识别接口返回的数据。请核对 Magpie 版本。',
};

const metric = (n: number | null) => n == null ? '—' : n.toLocaleString('zh-CN');
export function usagePanel(data: MagpieSummaryResponse, esc: (value:string) => string) {
  const notice = (state: MagpieState) => state === 'available' ? '' :
    '<p class="hint">' + (Object.hasOwn(status,state) ? status[state] : status.unsupported) + '</p>';
  const { usage, usage_state, quotas, quota_state } = data;
  const metrics = usage ? `
    <dl class="metrics">
      <div><dt>请求次数</dt><dd>${metric(usage.requests)}</dd></div>
      <div><dt>输入和输出 Token · 不含缓存</dt><dd>${metric(usage.tokens)}</dd></div>
    </dl>` : '';
  return `<h2>近 7 天 · 网关用量</h2>${notice(usage_state)}${metrics}
    <h2>订阅额度 · 缓存</h2>${notice(quota_state)}
    ${quotas.map((sub, index) => `<div class="catalog">
      <h3>${esc(sub.provider)} · 订阅 ${index+1}</h3>
      ${sub.windows.map(({name, used_percent, resets_at}) => {
        const reset = resets_at && Number.isFinite(Date.parse(resets_at))
          ? new Date(resets_at).toLocaleString('zh-CN') : '未知';
        return `<div class="entry">
          <div><strong>${esc(name)}</strong><small>重置时间 · ${reset}</small></div>
          ${used_percent == null ? '<span>已用比例未知</span>' :
            `<span>已用 ${metric(used_percent)}%</span><progress max="100" value="${used_percent}" aria-label="已用比例"></progress>`}
        </div>`;
      }).join('')}</div>`).join('')}`;
}
