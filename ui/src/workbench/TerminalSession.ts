// 终端通道的一条会话：WebSocket、输出确认（流控）和 resize 控制帧。不碰 xterm，
// 也不直接建 WebSocket（由调用方注入），所以能用一个假 socket 单测。
// 协议见 crates/creance/src/term.rs：输入永远是二进制帧；服务端只回二进制的
// 输出，所以粘贴出来的文字冒充不了控制帧。
export const MAX_COLS = 500;
export const MAX_ROWS = 200;
/** WebSocket.OPEN，自己写一份是为了不依赖浏览器全局。 */
export const SOCKET_OPEN = 1;

export interface TermSocket {
  readonly readyState: number;
  binaryType: string;
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: ArrayBuffer | string }) => void) | null;
  onclose: ((event: { code: number; reason: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  send(data: string | ArrayBuffer | Uint8Array): void;
  close(): void;
}

export interface SessionHooks {
  /** 客体输出了这些字节；`acked` 等它们写进终端之后再调——serve 拿这个确认当背压。 */
  onOutput: (bytes: Uint8Array, acked: () => void) => void;
  onOpen: () => void;
  /** `byUs`：是页签关掉了它；否则是连接断了。 */
  onClose: (byUs: boolean, code: number) => void;
}

export function termUrl(agent: string, token: string, cols: number, rows: number, location_: { protocol: string; host: string }): string {
  const proto = location_.protocol === 'https:' ? 'wss' : 'ws';
  const q = new URLSearchParams({ token, agent, cols: String(cols), rows: String(rows) });
  return `${proto}://${location_.host}/api/term?${q}`;
}

/** 服务端的握手和 resize 帧用同一套上下限；出界的帧不发。 */
export function sizeAllowed(cols: number, rows: number): boolean {
  return Number.isInteger(cols) && Number.isInteger(rows) && cols >= 1 && cols <= MAX_COLS && rows >= 1 && rows <= MAX_ROWS;
}

export class TerminalSession {
  private socket: TermSocket;
  private encoder = new TextEncoder();
  private closedByUs = false;

  constructor(url: string, private hooks: SessionHooks, make: (url: string) => TermSocket = (u) => new WebSocket(u) as unknown as TermSocket) {
    this.socket = make(url);
    this.socket.binaryType = 'arraybuffer';
    this.socket.onopen = () => hooks.onOpen();
    this.socket.onmessage = (event) => this.receive(event.data);
    this.socket.onclose = (event) => hooks.onClose(this.closedByUs, event.code);
    // 断开的事由随后的 close 事件说；这里没有可说的。
    this.socket.onerror = () => {};
  }

  get isOpen(): boolean {
    return this.socket.readyState === SOCKET_OPEN;
  }

  private receive(data: ArrayBuffer | string) {
    if (typeof data === 'string') return;
    const bytes = new Uint8Array(data);
    this.hooks.onOutput(bytes, () => this.ack(bytes.byteLength));
  }

  /** 只在连接还开着的时候确认；写完才发现断了，就不对着死连接说话。 */
  ack(bytes: number): void {
    if (this.isOpen) this.socket.send(JSON.stringify({ creance: 'output-ack', bytes }));
  }

  input(text: string): void {
    if (this.isOpen) this.socket.send(this.encoder.encode(text));
  }

  resize(cols: number, rows: number): void {
    if (this.isOpen && sizeAllowed(cols, rows)) {
      this.socket.send(JSON.stringify({ creance: 'resize', cols, rows }));
    }
  }

  close(): void {
    this.closedByUs = true;
    if (this.isOpen) this.socket.close();
  }
}
