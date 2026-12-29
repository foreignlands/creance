import { afterEach, expect, it, vi } from 'vitest';
import { displaySession } from './session';

vi.mock('./controls', () => ({
  attachControls: (_: unknown, send: (p: Uint8Array) => void) => ({
    requestWindowClose: () => send(Uint8Array.of(1, ...Array(15).fill(0))),
    close: () => send(Uint8Array.of(3, ...Array(15).fill(0))),
  }),
}));
vi.mock('./media', () => ({
  readDisplayRecord: (kind: number) => ({ kind, w: 1920, h: 1080 }),
  painter: (_: unknown, paint: () => void) => ({ paint, stop() {} }),
}));
afterEach(() => vi.unstubAllGlobals());

function viewer() {
  const order: number[] = [];
  let socket!: Socket;
  class Socket {
    static OPEN = 1;
    readyState = 1;
    bufferedAmount = 0;
    onmessage!: (e: {data:number}) => void;
    constructor() { socket = this; }
    send(p: Uint8Array) { order.push(p[0]); }
    close() { order.push(-1); }
  }
  vi.stubGlobal('WebSocket', Socket);
  let resize!: () => void;
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: () => void) { resize = callback; }
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal('VideoDecoder', class {});
  const element = () => ({ append() {}, replaceChildren() {}, remove() {}, style: {} });
  const canvas = Object.assign(element(), { width: 300, height: 150 });
  const viewport = Object.assign(element(), { clientWidth: 1024, clientHeight: 696 });
  vi.stubGlobal('document', { createElement: (tag: string) => tag === 'canvas' ? canvas : viewport });
  const failure = vi.fn();
  const client = displaySession(element() as unknown as HTMLElement, 'ws://localhost/', vi.fn(), failure);
  socket.onmessage({ data: 0 });
  socket.onmessage({ data: 2 });
  return { socket, order, client, failure, canvas, viewport, resize };
}

it('shows the full guest in a small window without stretching it in a larger one', () => {
  const { canvas, viewport, resize, client, order } = viewer();
  expect(canvas.style).toMatchObject({ width: '1024px', height: '576px' });
  viewport.clientHeight = 450;
  resize();
  expect(canvas.style).toMatchObject({ width: '800px', height: '450px' });
  viewport.clientWidth = 2560;
  viewport.clientHeight = 1440;
  resize();
  expect(canvas.style).toMatchObject({ width: '1920px', height: '1080px' });
  client.fit('native');
  viewport.clientWidth = 1024;
  resize();
  expect(canvas.style).toMatchObject({ width: '1920px', height: '1080px' });
  client.fit('shrink');
  expect(canvas.style).toMatchObject({ width: '1024px', height: '576px' });
  expect([canvas.width, canvas.height]).toEqual([1920,1080]);
  expect(order).toEqual([5]);
});

it('forwards the close shortcut only to a live control channel', () => {
  const { client, order } = viewer();
  client.requestWindowClose();
  expect(order).toEqual([5,1]);
  client.close();
  client.requestWindowClose();
  expect(order).toEqual([5,1,3,-1]);
});

it('queues release before closing an active WebSocket exactly once', () => {
  const { client, order } = viewer();
  client.close();
  client.close();
  expect(order).toEqual([5, 3, -1]);
});

it('stops once when the outgoing command queue is full', () => {
  const { socket, order, failure } = viewer();
  socket.bufferedAmount = 65537;
  socket.onmessage({ data: 1 });
  expect(order).toEqual([5, -1]);
  expect(failure).toHaveBeenCalledTimes(1);
});
