// 应用壳组件 — DESIGN-SPEC §4 几何、§5 组件表。受控组件：状态由调用方持有，
// 这里只做结构、键盘与无障碍语义；视觉全在 components/*.css。
// 不含业务判定（PRODUCT-PROMPT §7 护栏一）：盾牌、环境状态等文字由调用方给。
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent, ReactNode } from 'react';
import { ChevronRight, Search, X } from '../icons';

/* 在一组同类控件间用方向键移动焦点（WAI-ARIA roving focus）。 */
function roveFocus(e: KeyboardEvent<HTMLElement>, selector: string, keys: { prev: string; next: string }) {
  const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>(selector)).filter((el) => !el.hasAttribute('disabled'));
  const i = items.indexOf(document.activeElement as HTMLElement);
  if (i < 0) return;
  const to = e.key === keys.next ? (i + 1) % items.length
    : e.key === keys.prev ? (i - 1 + items.length) % items.length
    : e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : -1;
  if (to < 0) return;
  e.preventDefault();
  items[to].focus();
}

/* ---------- AppShell ---------- */
export function AppShell({ native = false, activity, sidebar, workspace, drawer, statusbar, overlay }: {
  native?: boolean; activity: ReactNode; sidebar: ReactNode; workspace: ReactNode;
  drawer?: ReactNode; statusbar: ReactNode; overlay?: ReactNode;
}) {
  return (
    <div className="c-shell" data-shell={native ? 'native' : 'browser'}>
      <div className="c-shell__drag" />
      {activity}
      {sidebar}
      <main className="c-workspace">
        <div className="c-workspace__main">{workspace}</div>
        {drawer}
      </main>
      {statusbar}
      {overlay}
    </div>
  );
}

/* ---------- ActivityBar ---------- */
export interface ActivityItem { id: string; label: string; icon: ReactNode }
export function ActivityBar({ items, footer = [], active, onSelect, disabledReason }: {
  items: ActivityItem[]; footer?: ActivityItem[]; active?: string;
  onSelect?: (id: string) => void;
  /** 整栏禁用时的原因（如「完成设置后可用」）；禁用控件保留原位并说明原因。 */
  disabledReason?: string;
}) {
  const disabled = Boolean(disabledReason);
  const button = (it: ActivityItem) => {
    const on = active === it.id && !disabled;
    return (
      <button key={it.id} type="button" title={disabledReason ?? it.label} aria-label={it.label}
        aria-current={on ? 'page' : undefined} disabled={disabled}
        className={`c-activity__button ${on ? 'c-activity__button--active' : ''}`}
        onClick={() => onSelect?.(it.id)}>
        {it.icon}
      </button>
    );
  };
  return (
    <nav className="c-activity" aria-label="主导航"
      onKeyDown={(e) => roveFocus(e, '.c-activity__button', { prev: 'ArrowUp', next: 'ArrowDown' })}>
      {items.map(button)}
      <div className="c-activity__spacer" />
      {footer.map(button)}
    </nav>
  );
}

/* ---------- Sidebar ---------- */
export function Sidebar({ title, actions, onSearch, searchLabel = '搜索或执行操作', children }: {
  title: string; actions?: ReactNode; onSearch?: () => void; searchLabel?: string; children?: ReactNode;
}) {
  return (
    <aside className="c-sidebar" aria-label={title}>
      <div className="c-sidebar__header">
        <span className="c-sidebar__title">{title}</span>
        {actions}
      </div>
      {onSearch && (
        <button type="button" className="c-sidebar__search" onClick={onSearch} aria-keyshortcuts="Meta+K">
          <Search size={14} />
          <span className="c-sidebar__searchtext">{searchLabel}</span>
          <kbd className="c-kbd">⌘K</kbd>
        </button>
      )}
      <div className="c-sidebar__scroll">{children}</div>
    </aside>
  );
}
export function SidebarSection({ heading, children }: { heading?: string; children: ReactNode }) {
  return (
    <div className="c-sidebar__section" role="group" aria-label={heading}>
      {heading && <div className="c-sidebar__heading">{heading}</div>}
      {children}
    </div>
  );
}

/* ---------- TabBar / Tab ---------- */
/* 页签本体与关闭按钮是并列的两个按钮（不嵌套交互元素）；方向键在页签间移动，
   Delete/Backspace 关闭当前页签。 */
export function Tab({ label, icon, active, hasOutput, closing, onSelect, onClose }: {
  label: string; icon?: ReactNode; active?: boolean; hasOutput?: boolean; closing?: boolean;
  onSelect?: () => void; onClose?: () => void;
}) {
  return (
    <div className={`c-tab ${active ? 'c-tab--active' : ''} ${closing ? 'c-tab--closing' : ''}`}>
      <button type="button" role="tab" className="c-tab__main" aria-selected={Boolean(active)} tabIndex={active ? 0 : -1}
        onClick={onSelect}
        onKeyDown={(e) => {
          if (onClose && (e.key === 'Delete' || e.key === 'Backspace')) { e.preventDefault(); onClose(); }
        }}>
        {icon}
        <span className="c-tab__label">{label}</span>
        {hasOutput && <span className="c-tab__dot" aria-label="有新输出" />}
      </button>
      {onClose && (
        <button type="button" className="c-tab__close" tabIndex={-1} aria-label={`关闭 ${label}`} onClick={onClose}>
          <X size={12} />
        </button>
      )}
    </div>
  );
}
export function TabBar({ children, leading, trailing, label = '工作区页签' }: {
  children?: ReactNode; leading?: ReactNode; trailing?: ReactNode; label?: string;
}) {
  return (
    <div className="c-tabbar">
      <div className="c-tabbar__tabs" role="tablist" aria-label={label}
        onKeyDown={(e) => roveFocus(e, '[role="tab"]', { prev: 'ArrowLeft', next: 'ArrowRight' })}>
        {children}
      </div>
      {leading}
      <div className="c-tabbar__spacer" />
      {trailing}
    </div>
  );
}

/* ---------- Drawer ---------- */
export interface DrawerTab { id: string; label: string; count?: number; live?: boolean }
export function Drawer({ expanded, onToggle, tabs, activeTab, onTab, children }: {
  expanded: boolean; onToggle?: () => void; tabs: DrawerTab[]; activeTab?: string;
  onTab?: (id: string) => void; children?: ReactNode;
}) {
  const bodyId = useId();
  return (
    <section className={`c-drawer ${expanded ? 'c-drawer--expanded' : 'c-drawer--collapsed'}`} aria-label="任务与日志">
      <div className="c-drawer__header">
        <button type="button" className="c-drawer__chev" aria-expanded={expanded} aria-controls={bodyId}
          aria-label={expanded ? '收起抽屉' : '展开抽屉'} onClick={onToggle}>
          <ChevronRight size={14} />
        </button>
        {tabs.map((t) => (
          <button key={t.id} type="button"
            className={`c-drawer__tab ${expanded && activeTab === t.id ? 'c-drawer__tab--active' : ''}`}
            onClick={() => { onTab?.(t.id); if (!expanded) onToggle?.(); }}>
            {t.label}
            {t.count !== undefined && <span className={`c-drawer__count ${t.live ? 'c-drawer__count--live' : ''}`}>{t.count}</span>}
          </button>
        ))}
      </div>
      {expanded && <div className="c-drawer__body" id={bodyId}>{children}</div>}
    </section>
  );
}

/* ---------- StatusBar ---------- */
export function StatusBar({ children }: { children: ReactNode }) {
  return (
    <footer className="c-statusbar-wrap">
      <div className="c-statusbar" role="status" aria-live="polite">{children}</div>
    </footer>
  );
}
export function StatusBarSpacer() { return <span className="c-statusbar__spacer" />; }

/* ---------- CommandPalette ---------- */
export interface PaletteItem { id: string; label: string; icon?: ReactNode; meta?: string; keywords?: string[] }
export interface PaletteGroup { label: string; items: PaletteItem[] }

/** 按标签与关键词过滤（不区分大小写），空组被剔除。纯函数，便于单测。 */
export function filterPalette(groups: PaletteGroup[], query: string): PaletteGroup[] {
  const q = query.trim().toLowerCase();
  return groups
    .map((g) => ({ ...g, items: g.items.filter((it) => !q || [it.label, ...(it.keywords ?? [])].some((s) => s.toLowerCase().includes(q))) }))
    .filter((g) => g.items.length > 0);
}

function highlight(text: string, q: string): ReactNode {
  if (!q) return text;
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  if (i < 0) return text;
  return <>{text.slice(0, i)}<mark>{text.slice(i, i + q.length)}</mark>{text.slice(i + q.length)}</>;
}

/** ⌘K / Ctrl+K 打开命令面板。 */
export function useCommandPaletteHotkey(onOpen: () => void) {
  useEffect(() => {
    const h = (e: globalThis.KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); onOpen(); }
    };
    window.addEventListener('keydown', h);
    return () => window.removeEventListener('keydown', h);
  }, [onOpen]);
}

/* 组合框 + 列表框（WAI-ARIA combobox 模式）：焦点始终在输入框，
   ↑↓ 移动 aria-activedescendant，↵ 执行，Esc 关闭；关闭后焦点交还打开前的元素。 */
export function CommandPalette({ open, groups, onRun, onClose, initialQuery = '', autoFocus = true, placeholder = '搜索操作、节点、设置' }: {
  open: boolean; groups: PaletteGroup[]; onRun: (id: string) => void; onClose: () => void;
  initialQuery?: string; autoFocus?: boolean; placeholder?: string;
}) {
  const [query, setQuery] = useState(initialQuery);
  const [active, setActive] = useState(0);
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const restoreRef = useRef<Element | null>(null);

  const filtered = useMemo(() => filterPalette(groups, query), [groups, query]);
  const flat = filtered.flatMap((g) => g.items);

  useEffect(() => { setActive(0); }, [query]);
  useEffect(() => {
    if (!open) return;
    restoreRef.current = document.activeElement;
    if (autoFocus) inputRef.current?.focus();
    return () => { (restoreRef.current as HTMLElement | null)?.focus?.(); };
  }, [open, autoFocus]);

  if (!open) return null;
  const optId = (i: number) => `${listId}-${i}`;
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => (flat.length ? (a + 1) % flat.length : 0)); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => (flat.length ? (a - 1 + flat.length) % flat.length : 0)); }
    else if (e.key === 'Enter') { e.preventDefault(); if (flat[active]) onRun(flat[active].id); }
    else if (e.key === 'Escape') { e.preventDefault(); onClose(); }
  };
  let n = -1;
  return (
    <div className="c-palette-scrim" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="c-palette" role="dialog" aria-modal="true" aria-label="命令面板">
        <div className="c-palette__input">
          <Search size={18} />
          <input ref={inputRef} value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={onKeyDown}
            placeholder={placeholder} role="combobox" aria-expanded="true" aria-controls={listId}
            aria-activedescendant={flat.length ? optId(active) : undefined} aria-autocomplete="list" aria-label="搜索" />
          <kbd className="c-kbd">esc</kbd>
        </div>
        <div className="c-palette__list" id={listId} role="listbox" aria-label="结果">
          {filtered.length === 0 && <div className="c-palette__empty">没有匹配的操作</div>}
          {filtered.map((g) => (
            <div key={g.label} role="group" aria-label={g.label}>
              <div className="c-palette__group" aria-hidden="true">{g.label}</div>
              {g.items.map((it) => {
                n += 1;
                const i = n;
                return (
                  <div key={it.id} id={optId(i)} role="option" aria-selected={i === active}
                    className={`c-palette__item ${i === active ? 'c-palette__item--active' : ''}`}
                    onMouseMove={() => setActive(i)} onClick={() => onRun(it.id)}>
                    {it.icon && <span className="c-palette__icon">{it.icon}</span>}
                    <span className="c-palette__label">{highlight(it.label, query.trim())}</span>
                    {it.meta && <span className="c-palette__meta">{it.meta}</span>}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
        <div className="c-palette__foot" aria-hidden="true">
          <span><kbd className="c-kbd">↑</kbd><kbd className="c-kbd">↓</kbd>选择</span>
          <span><kbd className="c-kbd">↵</kbd>执行</span>
          <span><kbd className="c-kbd">⌘K</kbd>随时打开</span>
        </div>
      </div>
    </div>
  );
}
