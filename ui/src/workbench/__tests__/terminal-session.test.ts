import { describe, expect, it } from 'vitest';
import { TerminalSession, sizeAllowed, termUrl, type TermSocket } from '../TerminalSession';

/** 一个假 socket：记下发出去的每一帧，测试再让服务端「回话」。 */
class FakeSocket implements TermSocket {
  readyState = 0;
  binaryType = 'blob';
  onopen: TermSocket['onopen'] = null;
  onmessage: TermSocket['onmessage'] = null;
  onclose: TermSocket['onclose'] = null;
  onerror: TermSocket['onerror'] = null;
  sent: Array<{ kind: 'text' | 'binary'; data: string | number[] }> = [];
  send(data: string | ArrayBuffer | Uint8Array): void {
    if (typeof data === 'string') this.sent.push({ kind: 'text', data });
    else this.sent.push({ kind: 'binary', data: Array.from(data instanceof ArrayBuffer ? new Uint8Array(data) : data) });
  }
  close(): void { this.readyState = 3; }
  open() { this.readyState = 1; this.onopen?.({}); }
  server(data: ArrayBuffer | string) { this.onmessage?.({ data }); }
  drop(code = 1006) { this.readyState = 3; this.onclose?.({ code, reason: '' }); }
}

function makeSession() {
  const socket = new FakeSocket();
  const log: string[] = [];
  const pendingAcks: Array<() => void> = [];
  const session = new TerminalSession(
    termUrl('terminal', 'tok', 100, 30, { protocol: 'http:', host: '127.0.0.1:50781' }),
    {
      onOutput: (_bytes, acked) => pendingAcks.push(acked),
      onOpen: () => log.push('open'),
      onClose: (byUs, code) => log.push(`close byUs=${byUs} code=${code}`),
    },
    () => socket,
  );
  return { socket, log, pendingAcks, session };
}

const textFrames = (s: FakeSocket) => s.sent.filter((f) => f.kind === 'text').map((f) => JSON.parse(f.data as string));

describe('termUrl', () => {
  it('puts the token, the agent and the size on the query, over ws or wss', () => {
    expect(termUrl('terminal', 'a b', 80, 24, { protocol: 'http:', host: 'h:1' })).toBe('ws://h:1/api/term?token=a+b&agent=terminal&cols=80&rows=24');
    expect(termUrl('claude-code', 't', 80, 24, { protocol: 'https:', host: 'h' })).toBe('wss://h/api/term?token=t&agent=claude-code&cols=80&rows=24');
  });
  it('asks for binary frames', () => {
    const { socket } = makeSession();
    expect(socket.binaryType).toBe('arraybuffer');
  });
});

describe('TerminalSession', () => {
  it('acknowledges output only once it was written, and with the byte count', () => {
    const { socket, pendingAcks } = makeSession();
    socket.open();
    socket.server(new Uint8Array([1, 2, 3]).buffer);
    socket.server(new Uint8Array([4]).buffer);
    // Nothing is acknowledged before the terminal has taken the bytes.
    expect(textFrames(socket)).toEqual([]);
    pendingAcks[1]();
    pendingAcks[0]();
    expect(textFrames(socket)).toEqual([
      { creance: 'output-ack', bytes: 1 },
      { creance: 'output-ack', bytes: 3 },
    ]);
  });
  it('does not acknowledge to a connection that closed while the bytes were being written', () => {
    const { socket, pendingAcks } = makeSession();
    socket.open();
    socket.server(new Uint8Array([1]).buffer);
    socket.drop();
    pendingAcks[0]();
    expect(textFrames(socket)).toEqual([]);
  });
  it('ignores text frames from the server: only binary is output', () => {
    const { socket, pendingAcks } = makeSession();
    socket.open();
    socket.server('{"creance":"output-ack","bytes":9}');
    expect(pendingAcks).toHaveLength(0);
  });
  it('sends typing as binary, never as text', () => {
    const { socket, session } = makeSession();
    socket.open();
    session.input('ls\r');
    expect(socket.sent).toEqual([{ kind: 'binary', data: [0x6c, 0x73, 0x0d] }]);
  });
  it('sends a resize frame inside the handshake bounds and drops what is outside', () => {
    const { socket, session } = makeSession();
    socket.open();
    session.resize(132, 43);
    session.resize(0, 43);
    session.resize(501, 43);
    session.resize(132.5, 43);
    session.resize(500, 200);
    expect(textFrames(socket)).toEqual([
      { creance: 'resize', cols: 132, rows: 43 },
      { creance: 'resize', cols: 500, rows: 200 },
    ]);
  });
  it('says nothing while the connection is not open', () => {
    const { socket, session } = makeSession();
    session.input('x');
    session.resize(80, 24);
    expect(socket.sent).toEqual([]);
  });
  it('tells a tab closing it from the connection dropping', () => {
    const mine = makeSession();
    mine.socket.open();
    mine.session.close();
    mine.socket.drop(1000);
    const dropped = makeSession();
    dropped.socket.open();
    dropped.socket.drop(1006);
    expect(mine.log).toEqual(['open', 'close byUs=true code=1000']);
    expect(dropped.log).toEqual(['open', 'close byUs=false code=1006']);
  });
});

describe('sizeAllowed', () => {
  it('is the same rule as the handshake', () => {
    expect(sizeAllowed(1, 1)).toBe(true);
    expect(sizeAllowed(500, 200)).toBe(true);
    expect(sizeAllowed(0, 24)).toBe(false);
    expect(sizeAllowed(80, 201)).toBe(false);
    expect(sizeAllowed(Number.NaN, 24)).toBe(false);
  });
});
