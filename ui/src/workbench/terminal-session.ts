import type { Terminal } from '@xterm/xterm';
import type { FitAddon } from '@xterm/addon-fit';

type Size = { cols: number; rows: number };

export function terminalSize(size: Size | undefined): size is Size {
  return !!size && Number.isInteger(size.cols) && size.cols > 0 &&
    Number.isInteger(size.rows) && size.rows > 0;
}

// A callback belongs to the xterm and socket it was registered with. In
// particular, a queued renderer ACK must never credit a replacement socket.
export function bindTerminalSession({
  terminal, socket, fitter, initialSize, onOpen, onClose, onError,
}: {
  terminal: Pick<Terminal, 'write' | 'onData' | 'onResize' | 'dispose'>;
  socket: WebSocket;
  fitter: Pick<FitAddon, 'fit'>;
  initialSize: Size;
  onOpen: () => void;
  onClose: () => void;
  onError: () => void;
}) {
  let disposed = false;
  let ended = false;
  let latest = initialSize;
  let sent = initialSize;
  const isLive = () => !disposed && !ended;
  const canSend = () => isLive() && socket.readyState === 1;
  const encoder = new TextEncoder();

  function sendSize() {
    if (!canSend() || (latest.cols === sent.cols && latest.rows === sent.rows)) return;
    socket.send(JSON.stringify({ creance: 'resize', cols: latest.cols, rows: latest.rows }));
    sent = latest;
  }

  socket.binaryType = 'arraybuffer';
  socket.onopen = () => {
    if (!isLive()) return;
    sendSize();
    onOpen();
  };
  socket.onmessage = ({ data }) => {
    if (!isLive()) return;
    if (data instanceof ArrayBuffer) {
      const bytes = new Uint8Array(data);
      // Credit output only after xterm has consumed it.
      terminal.write(bytes, () => {
        if (canSend()) socket.send(JSON.stringify({ creance: 'output-ack', bytes: bytes.byteLength }));
      });
    } else {
      terminal.write(data);
    }
  };
  socket.onclose = () => {
    if (!isLive()) return;
    ended = true;
    onClose();
    terminal.write('\r\n[连接已关闭。再次点击侧栏中的代理可打开新终端。]\r\n');
  };
  socket.onerror = () => { if (isLive()) onError(); };
  const input = terminal.onData(data => {
    if (canSend()) socket.send(encoder.encode(data));
  });
  const resize = terminal.onResize(size => {
    if (!isLive() || !terminalSize(size)) return;
    latest = size;
    sendSize();
  });

  return {
    isLive,
    // A disconnected terminal remains readable/reflowable until dismissed.
    fit: () => { if (!disposed) fitter.fit(); },
    dispose() {
      if (disposed) return;
      disposed = true;
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      input.dispose();
      resize.dispose();
      try { socket.close(); } finally { terminal.dispose(); }
    },
  };
}
