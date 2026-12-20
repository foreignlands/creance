import { describe, expect, it, vi } from 'vitest';
import { bindTerminalSession } from '../terminal-session';

function fixture() {
  const initialSize = { cols: 80, rows: 24 };
  const notify = { input: (_: string) => {}, size: (_: typeof initialSize) => {} };
  const inputDispose = vi.fn();
  const resizeDispose = vi.fn();
  const terminal = {
    write: vi.fn<(data: string | Uint8Array, ack?: () => void) => void>(),
    dispose: vi.fn(),
    onData: (fn: typeof notify.input) => {
      notify.input = fn;
      return { dispose: inputDispose };
    },
    onResize: (fn: typeof notify.size) => {
      notify.size = fn;
      return { dispose: resizeDispose };
    },
  };
  const socket = {
    binaryType: '', readyState: 0,
    onopen: null as (() => void) | null,
    onmessage: null as ((event: { data: string | ArrayBuffer }) => void) | null,
    onclose: null as (() => void) | null,
    onerror: null as (() => void) | null,
    close: vi.fn(),
    send: vi.fn(),
  };
  const fitter = { fit: vi.fn() };
  const onClose = vi.fn(), onOpen = vi.fn(), onError = vi.fn();
  const session = bindTerminalSession({
    terminal, socket: socket as unknown as WebSocket, fitter, initialSize, onClose, onOpen, onError,
  });
  function open() {
    socket.readyState = 1;
    socket.onopen?.();
  }
  return { socket, terminal, session, notify, open, onClose, onOpen, onError, inputDispose, resizeDispose, fitter };
}

describe('workbench terminal session', () => {
  it('acknowledges only after the owning renderer consumes the bytes; sends input as bytes', () => {
    const a = fixture();
    a.open();
    const output = new Uint8Array([65, 66, 67]);
    a.socket.onmessage?.({ data: output.buffer });
    expect(a.terminal.write.mock.calls[0][0]).toEqual(output);
    expect(a.socket.send).not.toHaveBeenCalled();
    a.terminal.write.mock.calls[0][1]?.();
    expect(a.socket.send).toHaveBeenNthCalledWith(1, '{"creance":"output-ack","bytes":3}');
    a.notify.input('你好');
    expect(a.socket.send).toHaveBeenNthCalledWith(2, new TextEncoder().encode('你好'));
  });

  it('discards pending events and credit from a replaced terminal', () => {
    const a = fixture();
    a.open();
    const old = { ...a.socket };
    const data = { data: new Uint8Array([65]).buffer };
    old.onmessage?.(data);
    const ack = a.terminal.write.mock.calls[0][1];
    a.socket.close.mockImplementation(() => old.onclose?.());
    a.session.dispose();
    a.session.dispose();
    const b = fixture();
    b.open();
    old.onopen?.();
    old.onmessage?.(data);
    old.onclose?.();
    old.onerror?.();
    ack?.();
    a.notify.size({ cols: 90, rows: 30 });
    a.notify.input('old');
    a.session.fit();

    expect(a.socket.send).not.toHaveBeenCalled();
    expect(a.socket.close).toHaveBeenCalledTimes(1);
    expect(a.terminal.write).toHaveBeenCalledTimes(1);
    expect(a.terminal.dispose).toHaveBeenCalledTimes(1);
    expect(a.resizeDispose).toHaveBeenCalledTimes(1);
    expect(a.inputDispose).toHaveBeenCalledTimes(1);
    expect(a.onOpen).toHaveBeenCalledTimes(1);
    expect(a.onClose).not.toHaveBeenCalled();
    expect(a.onError).not.toHaveBeenCalled();
    expect(a.fitter.fit).not.toHaveBeenCalled();
    expect(b.socket.send).not.toHaveBeenCalled();
    expect(b.terminal.write).not.toHaveBeenCalled();
    b.notify.size({ cols: 92, rows: 31 });
    expect(b.socket.send).toHaveBeenCalledWith('{"creance":"resize","cols":92,"rows":31}');
  });

  it('forwards only changed, valid dimensions, including the latest size pending handshake', () => {
    const a = fixture();
    a.notify.size({ cols: 70, rows: 21 });
    a.notify.size({ cols: 60, rows: 20 });
    a.notify.size({ cols: 0, rows: 0 });
    expect(a.socket.send).not.toHaveBeenCalled();
    a.open();
    a.notify.size({ cols: 60, rows: 20 });
    a.notify.size({ cols: 72, rows: 26 });
    a.notify.size({ cols: 80, rows: 24 });
    expect(a.socket.send.mock.calls.flat()).toEqual([
      '{"creance":"resize","cols":60,"rows":20}',
      '{"creance":"resize","cols":72,"rows":26}',
      '{"creance":"resize","cols":80,"rows":24}',
    ]);
  });

  it('shows a real disconnect once and reflows locally without sending or automatically reopening', () => {
    const a = fixture();
    a.open();
    a.socket.onclose?.();
    a.socket.onclose?.();
    a.socket.onerror?.();
    a.notify.size({ cols: 64, rows: 18 });
    a.notify.input('must not be replayed');
    a.session.fit();
    expect(a.onClose).toHaveBeenCalledTimes(1);
    expect(a.onError).not.toHaveBeenCalled();
    expect(a.terminal.write).toHaveBeenCalledWith(expect.stringContaining('打开新终端'));
    expect(a.fitter.fit).toHaveBeenCalledTimes(1);
    expect(a.socket.send).not.toHaveBeenCalled();
  });
});
