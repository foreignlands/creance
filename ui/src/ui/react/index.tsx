// creance 组件库 — DESIGN-SPEC-0.10 §5 的 React 形态。
// 视觉全部走 tokens.css + components/*.css 的类，这里只做结构和状态拼装。
import type { ReactNode, ButtonHTMLAttributes, InputHTMLAttributes } from 'react';
import { LoaderCircle, CircleCheck, TriangleAlert, CircleAlert, Info, ShieldCheck, ShieldAlert, ShieldX, Shield, X } from '../icons';

/* ---------- Button ---------- */
type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';
export function Button({
  variant = 'secondary', size, busy, children, className = '', ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: ButtonVariant; size?: 'sm' | 'lg'; busy?: boolean }) {
  const cls = [
    'c-button',
    variant === 'primary' ? 'c-button--primary' : '',
    variant === 'ghost' ? 'c-button--ghost' : '',
    variant === 'danger' ? 'c-button--danger' : '',
    size === 'sm' ? 'c-button--sm' : '',
    size === 'lg' ? 'c-button--lg' : '',
    busy ? 'c-button--busy' : '',
    className,
  ].filter(Boolean).join(' ');
  return (
    <button className={cls} disabled={busy || rest.disabled} {...rest}>
      {busy && <LoaderCircle size={14} className="c-spin" />}
      {children}
    </button>
  );
}

/* ---------- IconButton ---------- */
export function IconButton({ children, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button className={`c-icon-button ${className}`} {...rest}>{children}</button>;
}

/* ---------- Field ---------- */
export function Field({ label, help, error, children }: { label: string; help?: string; error?: string; children: ReactNode }) {
  return (
    <label className={`c-field ${error ? 'c-field--error' : ''}`}>
      <span className="c-field__label">{label}</span>
      {children}
      {error ? <span className="c-field__error">{error}</span> : help ? <span className="c-field__help">{help}</span> : null}
    </label>
  );
}
export function Input(props: InputHTMLAttributes<HTMLInputElement> & { large?: boolean }) {
  const { large, ...rest } = props;
  return <input className={`c-field__input ${large ? 'c-field__input--lg' : ''}`} {...rest} />;
}
export function Switch({ checked, onToggle }: { checked: boolean; onToggle?: () => void }) {
  return <button type="button" className="c-switch" role="switch" aria-checked={checked} onClick={onToggle} />;
}

/* ---------- SegmentedControl ---------- */
export function SegmentedControl({ options, value, onChange }: { options: string[]; value: string; onChange?: (v: string) => void }) {
  return (
    <div className="c-segmented" role="tablist">
      {options.map((o) => (
        <button key={o} role="tab" aria-selected={o === value}
          className={`c-segmented__item ${o === value ? 'c-segmented__item--active' : ''}`}
          onClick={() => onChange?.(o)}>{o}</button>
      ))}
    </div>
  );
}

/* ---------- Badge ---------- */
export function Badge({ children, tone }: { children: ReactNode; tone?: 'accent' | 'ok' | 'warn' | 'bad' }) {
  return <span className={`c-badge ${tone ? `c-badge--${tone}` : ''}`}>{children}</span>;
}

/* ---------- Shield ---------- */
export type ShieldState = 'ok' | 'warn' | 'bad' | 'off';
export function ShieldIndicator({ state, text, onClick }: { state: ShieldState; text: string; onClick?: () => void }) {
  const Icon = state === 'ok' ? ShieldCheck : state === 'warn' ? ShieldAlert : state === 'bad' ? ShieldX : Shield;
  return (
    <button className={`c-shield c-shield--${state}`} onClick={onClick}>
      <Icon size={14} />
      <span>{text}</span>
    </button>
  );
}

/* ---------- Tab ---------- */
export function Tab({ label, icon, active, hasOutput, closing, onClose }: {
  label: string; icon?: ReactNode; active?: boolean; hasOutput?: boolean; closing?: boolean; onClose?: () => void;
}) {
  return (
    <button className={`c-tab ${active ? 'c-tab--active' : ''} ${closing ? 'c-tab--closing' : ''}`}>
      {icon}
      <span className="c-tab__label">{label}</span>
      {hasOutput && <span className="c-tab__dot" />}
      {onClose && (
        <span
          className="c-tab__close"
          role="button"
          tabIndex={0}
          aria-label={`关闭 ${label}`}
          onClick={(e) => { e.stopPropagation(); onClose(); }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              e.stopPropagation();
              onClose();
            }
          }}
        >
          <X size={12} />
        </span>
      )}
    </button>
  );
}

/* ---------- StatusBar ---------- */
export function StatusBarItem({ children, onClick }: { children: ReactNode; onClick?: () => void }) {
  return <button className="c-statusbar__item" onClick={onClick}>{children}</button>;
}
export function StatusBarSep() { return <span className="c-statusbar__sep" />; }

/* ---------- NodeTable ---------- */
export interface NodeRow {
  name: string; region: string; protocol: string; source: string; current?: boolean;
}
export function NodeTable({ rows, selected, state }: { rows: NodeRow[]; selected?: string; state?: 'loading' | 'empty' | 'error' }) {
  if (state === 'loading') {
    return (
      <div className="c-node-table">
        <div className="c-node-table__search"><span className="c-skeleton" style={{ width: 120, height: 14 }} /></div>
        {[0, 1, 2].map((i) => (
          <div key={i} className="c-node-table__row"><span className="c-skeleton" style={{ width: `${140 - i * 30}px`, height: 13 }} /></div>
        ))}
      </div>
    );
  }
  return (
    <div className="c-node-table">
      <div className="c-node-table__search">
        <input placeholder="搜索节点" readOnly />
      </div>
      <div className="c-node-table__head">
        <span>名称</span><span>地区</span><span>协议</span><span>来源</span><span>状态</span>
      </div>
      {state === 'empty' && <div style={{ padding: 'var(--sp-6)', textAlign: 'center', color: 'var(--text-3)', fontSize: 'var(--text-sm)' }}>还没有节点——先导入订阅</div>}
      {state === 'error' && <div style={{ padding: 'var(--sp-6)', textAlign: 'center', color: 'var(--bad)', fontSize: 'var(--text-sm)' }}>加载失败——检查网络后重试</div>}
      {!state && rows.map((r) => (
        <div key={r.name} className={`c-node-table__row ${selected === r.name ? 'c-node-table__row--selected' : ''}`}>
          <span className="c-node-table__name">{r.name}</span>
          <Badge>{r.region}</Badge>
          <span style={{ color: 'var(--text-2)' }}>{r.protocol}</span>
          <span style={{ color: 'var(--text-2)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{r.source}</span>
          <span className={`c-node-table__state ${r.current ? 'c-node-table__state--current' : ''}`}>
            {r.current && <CircleCheck size={12} />}
            {r.current ? '当前' : '可选'}
          </span>
        </div>
      ))}
    </div>
  );
}

/* ---------- AgentTile ---------- */
export type AgentState = 'not-installed' | 'installing' | 'installed' | 'running' | 'unavailable';
export function AgentTile({ icon, name, state, hint }: { icon: ReactNode; name: string; state: AgentState; hint?: string }) {
  const stateText = {
    'not-installed': '', installing: '安装中', installed: '已安装', running: '运行中', unavailable: '不可用',
  }[state];
  const stateCls = state === 'running' ? 'c-agent-tile__state--ok' : state === 'installing' ? 'c-agent-tile__state--busy' : state === 'installed' ? 'c-agent-tile__state--installed' : '';
  return (
    <button className={`c-agent-tile ${state === 'unavailable' ? 'c-agent-tile--unavailable' : ''}`} title={hint}>
      <span className="c-agent-tile__icon">{icon}</span>
      <span className="c-agent-tile__name">{name}</span>
      {stateText && <span className={`c-agent-tile__state ${stateCls}`}>{stateText}</span>}
    </button>
  );
}

/* ---------- EnvListItem ---------- */
export function EnvListItem({ name, region, state, meta, selected, label }: {
  name: string; region: string; state: 'ok' | 'off' | 'warn' | 'bad'; meta?: string; selected?: boolean; label?: string;
}) {
  const stateText = label ?? { ok: '已就绪', off: '已停止', warn: '有提醒', bad: '故障' }[state];
  return (
    <button className={`c-env-item ${selected ? 'c-env-item--selected' : ''}`}>
      <span className="c-env-item__main">
        <span className="c-env-item__name">{name}</span>
        <span className="c-env-item__sub">
          <span className={`c-env-item__dot c-env-item__dot--${state}`} />
          {stateText} · {region}
        </span>
      </span>
      {meta && <span className="c-env-item__meta">{meta}</span>}
    </button>
  );
}

/* ---------- EmptyState ---------- */
export function EmptyState({ icon, title, desc, primary, secondary, hint }: {
  icon: ReactNode; title: string; desc: string; primary?: ReactNode; secondary?: ReactNode; hint?: ReactNode;
}) {
  return (
    <div className="c-empty">
      <span className="c-empty__icon">{icon}</span>
      <h2 className="c-empty__title">{title}</h2>
      <p className="c-empty__desc">{desc}</p>
      {(primary || secondary) && <div className="c-empty__actions">{primary}{secondary}</div>}
      {hint && <p className="c-empty__hint">{hint}</p>}
    </div>
  );
}

/* ---------- Banner ---------- */
export function Banner({ tone, text, action, onDetail }: { tone: 'warn' | 'bad'; text: string; action?: string; onDetail?: boolean }) {
  return (
    <div className={`c-banner c-banner--${tone}`}>
      <span className="c-banner__icon">{tone === 'warn' ? <TriangleAlert size={16} /> : <CircleAlert size={16} />}</span>
      <span className="c-banner__text">{text}</span>
      {action && <button className="c-banner__action">{action}</button>}
      {onDetail && <button className="c-banner__detail">详情</button>}
    </div>
  );
}

/* ---------- TaskRow ---------- */
export function TaskRow({ name, steps, currentStep, elapsed, log, state }: {
  name: string; steps: number; currentStep: number; elapsed: string; log: string;
  state?: 'running' | 'done' | 'failed' | 'cancelled';
}) {
  return (
    <div className={`c-task-row ${state === 'done' ? 'c-task-row--done' : ''} ${state === 'failed' ? 'c-task-row--failed' : ''} ${state === 'cancelled' ? 'c-task-row--cancelled' : ''}`}>
      <span className="c-task-row__name">{name}</span>
      <span className="c-task-row__steps">
        {Array.from({ length: steps }, (_, i) => (
          <span key={i} className={`c-task-row__step ${i < currentStep ? 'c-task-row__step--done' : i === currentStep ? 'c-task-row__step--current' : ''}`} />
        ))}
      </span>
      <span className="c-task-row__elapsed">{elapsed}</span>
      <span className="c-task-row__log">{log}</span>
      {state === 'running' && <Button size="sm" variant="ghost">取消</Button>}
    </div>
  );
}

/* ---------- Toast ---------- */
export function Toast({ tone, text, action }: { tone: 'ok' | 'warn' | 'bad' | 'info'; text: string; action?: string }) {
  const Icon = tone === 'ok' ? CircleCheck : tone === 'warn' ? TriangleAlert : tone === 'bad' ? CircleAlert : Info;
  return (
    <div className={`c-toast c-toast--${tone}`}>
      <span className="c-toast__icon"><Icon size={16} /></span>
      <span className="c-toast__text">{text}</span>
      {action && <button className="c-toast__action">{action}</button>}
    </div>
  );
}

/* ---------- Dialog ---------- */
export function Dialog({ title, body, children }: { title: string; body: string; children?: ReactNode }) {
  return (
    <div className="c-dialog">
      <h2 className="c-dialog__title">{title}</h2>
      <p className="c-dialog__body">{body}</p>
      <div className="c-dialog__actions">{children}</div>
    </div>
  );
}

/* ---------- LogViewer ---------- */
export function LogViewer({ lines }: { lines: Array<{ ts: string; text: string; error?: boolean }> }) {
  if (lines.length === 0) return <div className="c-log-viewer"><div className="c-log-viewer__empty">还没有日志</div></div>;
  return (
    <div className="c-log-viewer">
      {lines.map((l, i) => (
        <div key={i} className={`c-log-viewer__line ${l.error ? 'c-log-viewer__line--error' : ''}`}>
          <span className="c-log-viewer__ts">{l.ts}</span>
          <span>{l.text}</span>
        </div>
      ))}
    </div>
  );
}
