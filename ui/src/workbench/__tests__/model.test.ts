import { describe, expect, it } from 'vitest';
import type { ReadinessAction, ReadinessResponse, StatusResponse } from '../../api/types.gen';
import {
  bannerOf, closeTab, commands, environmentName, markOutput, memoryText, newAgentTab, newTerminalTab,
  NO_TABS, openTab, selectTab, shieldOf, statusItems, type Status,
} from '../model';

const act = (id: ReadinessAction['id'], label: string): ReadinessAction => ({ id, label });
const row = (id: string, state: string, evidence: string, action?: ReadinessAction) => ({ id, state, evidence, action });
function readiness(shield: ReadinessResponse['shield'], label: string, reason = '', action?: ReadinessAction, rows: ReadinessResponse['rows'] = []): ReadinessResponse {
  return { shield, label, reason, action, rows, reminders: [] };
}
const up: ReadinessResponse['rows'] = [
  row('environment', 'ok', '运行中 · 完整'),
  row('network', 'ok', '已连接 · 授权还剩 12 分钟', act('run_security_check', '重新检查')),
  row('security_check', 'ok', '3 分钟前 · 全部通过', act('run_security_check', '重新检查')),
];
const open: StatusResponse['gate'] = { state: 'open', reason: '', opened_at: 1, lease_remaining_s: 720, wire: { state: 'ready' } };
function status(over: Partial<StatusResponse> = {}): Status {
  return {
    vm_running: true, selected: 'node-1', gate: open, environment: { name: '主号-US', hostname: null, specs: { cpus: 4, memory_bytes: 8 * 2 ** 30, disk_bytes: 0, arch: 'arm64' } },
    exit: { ip: '203.0.113.7', country: 'US', observed_at: 1, corroborated: true },
    readiness: readiness('ok', '已就绪', '', undefined, up),
    ...over,
  };
}

describe('tabs', () => {
  it('opens terminals one after another and one tab per agent', () => {
    const a = newAgentTab('claude-code', 'Claude Code');
    let s = openTab(NO_TABS, newTerminalTab());
    s = openTab(s, newTerminalTab());
    s = openTab(s, a);
    expect(s.tabs.map((t) => t.kind)).toEqual(['terminal', 'terminal', 'agent']);
    expect(s.active).toBe(a.id);
    s = openTab(s, newTerminalTab());
    const again = openTab(s, newAgentTab('claude-code', 'Claude Code'));
    expect(again.tabs).toHaveLength(4);
    expect(again.active).toBe(a.id);
  });
  it('closing the active tab moves to its neighbour; closing another changes nothing else', () => {
    const [t1, t2, t3] = [newTerminalTab(), newTerminalTab(), newTerminalTab()];
    let s = openTab(openTab(openTab(NO_TABS, t1), t2), t3);
    s = selectTab(s, t2.id);
    s = closeTab(s, t2.id);
    expect(s.active).toBe(t3.id);
    s = selectTab(s, t1.id);
    s = closeTab(s, t3.id);
    expect(s.active).toBe(t1.id);
    s = closeTab(s, t1.id);
    expect(s).toEqual(NO_TABS);
    expect(closeTab(s, 'nope')).toBe(s);
  });
  it('ignores selecting a tab that is not there', () => {
    const s = openTab(NO_TABS, newTerminalTab());
    expect(selectTab(s, 'nope')).toBe(s);
  });
  it('marks new output only on a tab that is not being watched', () => {
    const t1 = newTerminalTab();
    const t2 = newTerminalTab();
    const s = openTab(openTab(NO_TABS, t1), t2);
    expect(markOutput(s, t2.id).tabs.find((t) => t.id === t2.id)?.hasOutput).toBe(false);
    expect(markOutput(s, t1.id).tabs.find((t) => t.id === t1.id)?.hasOutput).toBe(true);
  });
});

describe('the shield', () => {
  it('is grey and says so when serve did not answer or said nothing', () => {
    expect(shieldOf(null)).toEqual({ tone: 'off', text: '状态未知' });
    expect(shieldOf({})).toEqual({ tone: 'off', text: '状态未知' });
    expect(shieldOf({ readiness: readiness('ok', '') })).toEqual({ tone: 'ok', text: '状态未知' });
  });
  it('takes its colour and its words from what Rust decided', () => {
    expect(shieldOf({ readiness: readiness('ok', '已就绪') })).toEqual({ tone: 'ok', text: '已就绪' });
    expect(shieldOf({ readiness: readiness('attention', '可用，2 项提醒') })).toEqual({ tone: 'warn', text: '可用，2 项提醒' });
    expect(shieldOf({ readiness: readiness('down', '网络已断开') })).toEqual({ tone: 'bad', text: '网络已断开' });
    expect(shieldOf({ readiness: readiness('unknown', '尚未设置') })).toEqual({ tone: 'off', text: '尚未设置' });
  });
});

describe('the status bar', () => {
  it('is empty until there is a verdict', () => {
    expect(statusItems(null)).toEqual([]);
  });
  it('names the environment with the evidence Rust wrote for each line', () => {
    expect(statusItems(status()).map((i) => i.text)).toEqual([
      '主号-US · 运行中 · 完整 · 8 GB',
      '已连接 · 授权还剩 12 分钟 · 出口 US',
      '安全检查 3 分钟前 · 全部通过',
    ]);
  });
  it('does not speak of an exit while the gate is not open, nor without a sample', () => {
    const closed = { ...open, state: 'closed' as const };
    expect(statusItems(status({ gate: closed }))[1].text).toBe('已连接 · 授权还剩 12 分钟');
    expect(statusItems(status({ exit: undefined }))[1].text).toBe('已连接 · 授权还剩 12 分钟');
  });
  it('says a line is not provided rather than inventing it', () => {
    const s = status({ readiness: readiness('ok', '已就绪', '', undefined, [up[0]]) });
    expect(statusItems(s).map((i) => i.text)).toEqual(['主号-US · 运行中 · 完整 · 8 GB', '未提供', '安全检查 未提供']);
  });
  it('never shows the instance hash as the name, and omits memory it was not given', () => {
    const s = status({ instance: 'creance-j1-1213-downloads-6a080994', environment: { name: null, hostname: null, specs: null } });
    expect(environmentName(s)).toBe('未命名环境');
    expect(statusItems(s)[0].text).toBe('未命名环境 · 运行中 · 完整');
  });
  it('formats memory as a whole number of GB when it is one', () => {
    expect(memoryText(undefined)).toBeNull();
    expect(memoryText(0)).toBeNull();
    expect(memoryText(8 * 2 ** 30)).toBe('8 GB');
    expect(memoryText(3.5 * 2 ** 30)).toBe('3.5 GB');
  });
});

describe('the banner', () => {
  it('is there only for amber and red', () => {
    expect(bannerOf(null)).toBeNull();
    expect(bannerOf({ readiness: readiness('ok', '已就绪') })).toBeNull();
    expect(bannerOf({ readiness: readiness('unknown', '正在创建') })).toBeNull();
  });
  it('carries the reason and the action Rust chose', () => {
    const action = act('connect', '连接网络');
    expect(bannerOf({ readiness: readiness('down', '网络未连接', '环境在运行，但还没有连上网络。', action) }))
      .toEqual({ tone: 'bad', text: '环境在运行，但还没有连上网络。', action: 'connect', actionLabel: '连接网络' });
    expect(bannerOf({ readiness: readiness('attention', '可用，1 项提醒', '还没有运行过安全检查。', act('run_security_check', '运行安全检查')) }))
      .toEqual({ tone: 'warn', text: '还没有运行过安全检查。', action: 'run_security_check', actionLabel: '运行安全检查' });
  });
});

describe('commands', () => {
  const agents = [{ id: 'claude-code', name: 'Claude Code', kind: 'cli', installable: true }];
  const ids = (s: Status | null) => commands(s, agents).flatMap((g) => g.items.map((i) => i.id));
  it('offers what the backend would take right now', () => {
    expect(ids(status())).toEqual(['terminal.new', 'network.disconnect', 'security.check', 'environment.stop', 'agent.open:claude-code']);
  });
  it('offers to connect only when the verdict says the network line wants it and a node is selected', () => {
    const networkDown = readiness('down', '网络未连接', '', act('connect', '连接网络'), [
      row('environment', 'ok', '运行中 · 完整'),
      row('network', 'down', '未连接', act('connect', '连接网络')),
      row('security_check', 'unknown', '环境运行之后再检查'),
    ]);
    expect(ids(status({ readiness: networkDown, gate: { ...open, state: 'closed' } }))).toEqual(['terminal.new', 'network.connect', 'environment.stop', 'agent.open:claude-code']);
    expect(ids(status({ readiness: networkDown, gate: { ...open, state: 'closed' }, selected: '' }))).not.toContain('network.connect');
  });
  it('offers to start a machine that is not running, and nothing about its network', () => {
    expect(ids(status({ vm_running: false }))).toEqual(['terminal.new', 'environment.start', 'agent.open:claude-code']);
  });
  it('with nothing from serve yet, only what needs no verdict (the agents come from their own endpoint)', () => {
    expect(ids(null)).toEqual(['terminal.new', 'environment.start', 'agent.open:claude-code']);
  });
});
