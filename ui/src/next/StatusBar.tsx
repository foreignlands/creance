import { useSyncExternalStore } from 'react';
import { statusStore } from './statusStore';

// 就绪状态条（ADR 验证组件）：只渲染后端真实字段，未知就显示未知——
// 提示词规则二的字面落地，不做任何界面侧猜测。
export function StatusBar() {
  const s = useSyncExternalStore(statusStore.subscribe, statusStore.snapshot);
  if (!s) return <footer className="statusbar">状态未知——serve 未应答</footer>;
  const core = s.core_running ? '运行中' : '已停止';
  const node = s.applied ? '已应用' : s.selected ? '已选择' : '未选择';
  return (
    <footer className="statusbar">
      <span>环境 {String(s.instance ?? '未知')}</span>
      <span>代理服务 {core}</span>
      <span>节点 {node}</span>
      <span>来源 {String(s.sources ?? 0)} · 节点数 {String(s.nodes ?? 0)}</span>
    </footer>
  );
}
