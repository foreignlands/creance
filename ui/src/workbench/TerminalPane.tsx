// 终端页签的内容：xterm 铺满页签（§7），一条会话一个 WebSocket。视觉全部来自
// 深色主题的 token——应用是浅色主题时终端也不变。断线时整块盖一层「重新连接」。
import { useCallback, useEffect, useRef, useState } from 'react';
import { Terminal, type ITheme } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import { mutationToken } from '../api/client';
import { Button } from '../ui/react';
import { TerminalSession } from './TerminalSession';

export type PaneState = 'connecting' | 'open' | 'closed';

function cssVar(root: HTMLElement, name: string): string {
  return getComputedStyle(root).getPropertyValue(name).trim();
}

/** 终端主题取自深色主题的 token：先量再还原根节点的主题，都在首帧之前。 */
export function termTheme(root: HTMLElement = document.documentElement): ITheme & { fontFamily: string } {
  const before = root.dataset.theme;
  root.dataset.theme = 'dark';
  const theme = {
    background: cssVar(root, '--term-bg') || cssVar(root, '--bg-panel'),
    foreground: cssVar(root, '--term-fg') || cssVar(root, '--text'),
    cursor: cssVar(root, '--term-fg'),
    cursorAccent: cssVar(root, '--term-bg'),
    selectionBackground: cssVar(root, '--bg-selected'),
    selectionInactiveBackground: cssVar(root, '--bg-hover'),
    black: cssVar(root, '--text'), brightBlack: cssVar(root, '--text-3'),
    // 其余 ANSI 色没有对应的 token，留给 xterm 自己的默认值。
    fontFamily: cssVar(root, '--font-mono'),
  };
  if (before === undefined) delete root.dataset.theme;
  else root.dataset.theme = before;
  return theme;
}

export function TerminalPane({ agent, active, onOutput }: { agent: string; active: boolean; onOutput: () => void }) {
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const session = useRef<TerminalSession | null>(null);
  const [state, setState] = useState<PaneState>('connecting');
  const theme = useRef<ReturnType<typeof termTheme> | null>(null);
  const onOutputRef = useRef(onOutput);
  onOutputRef.current = onOutput;

  const connect = useCallback(() => {
    const t = term.current;
    const f = fit.current;
    if (!t || !f) return;
    const dims = f.proposeDimensions() ?? { cols: 80, rows: 24 };
    setState('connecting');
    session.current?.close();
    session.current = new TerminalSession(
      `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/term?${new URLSearchParams({
        token: mutationToken(), agent, cols: String(dims.cols), rows: String(dims.rows),
      })}`,
      {
        // 确认在 xterm 把字节写完之后才发：serve 拿它当背压。
        onOutput: (bytes, acked) => { t.write(bytes, acked); onOutputRef.current(); },
        onOpen: () => setState('open'),
        onClose: (byUs) => { if (!byUs) setState('closed'); },
      },
    );
  }, [agent]);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    theme.current ??= termTheme();
    const t = new Terminal({
      cursorBlink: true, fontSize: 13, lineHeight: 1.35,
      fontFamily: theme.current.fontFamily, theme: theme.current, scrollback: 10_000,
    });
    const f = new FitAddon();
    t.loadAddon(f);
    t.open(el);
    f.fit();
    term.current = t;
    fit.current = f;
    t.onData((data) => session.current?.input(data));
    // fit 改了行列就告诉服务端：来一帧它改伪终端的尺寸，再给 ssh 发 SIGWINCH。
    t.onResize(({ cols, rows }) => session.current?.resize(cols, rows));
    connect();
    // 洪水般的输出不再走默认渲染器的重绘路径（和旧工作台一样懒加载；失败不致命）。
    let disposed = false;
    void import('@xterm/addon-webgl').then(({ WebglAddon }) => {
      if (disposed || term.current !== t) return;
      try { t.loadAddon(new WebglAddon()); } catch { /* 留在标准渲染器 */ }
    }).catch(() => { /* 留在标准渲染器 */ });
    const observer = new ResizeObserver(() => {
      if (el.clientWidth > 0 && el.clientHeight > 0) f.fit();
    });
    observer.observe(el);
    return () => {
      disposed = true;
      observer.disconnect();
      session.current?.close();
      session.current = null;
      t.dispose();
      term.current = null;
      fit.current = null;
    };
  }, [agent, connect]);

  useEffect(() => {
    if (active) term.current?.focus();
  }, [active, state]);

  return (
    <div className={`wb-pane ${active ? '' : 'wb-pane--hidden'}`} aria-hidden={!active}>
      <div ref={host} className="wb-term" />
      {state === 'closed' && (
        <div className="wb-term__overlay" role="alert">
          <div className="wb-term__card">
            <h2 className="wb-term__title">连接已断开</h2>
            <p className="wb-term__desc">环境还在运行的话，重新连接就能接着用；环境停了就先启动环境。</p>
            <Button variant="primary" onClick={connect}>重新连接</Button>
          </div>
        </div>
      )}
    </div>
  );
}
