import { attachControls } from './controls';
import { painter, readDisplayRecord } from './media';

export type DisplayScale = 'shrink' | 'native';

export function displaySession(host: HTMLElement, url: string, ready:()=>void, lost:(unsupported:boolean)=>void) {
  const ws = new WebSocket(url);
  ws.binaryType = 'arraybuffer';
  const viewport = document.createElement('div');
  const canvas = document.createElement('canvas');
  viewport.append(canvas);
  host.replaceChildren(viewport);
  let control: ReturnType<typeof attachControls> | undefined;
  let output: ReturnType<typeof painter> | undefined;
  let closed = false, shown = false;
  let scale: DisplayScale = 'shrink';
  function fit(mode: DisplayScale) {
    scale = mode;
    // Keep the backing store in guest pixels and never magnify a smaller display.
    const ratio = mode === 'shrink'
      ? Math.min(1, viewport.clientWidth / canvas.width, viewport.clientHeight / canvas.height)
      : 1;
    if (ratio <= 0) return;
    canvas.style.width = canvas.width * ratio + 'px';
    canvas.style.height = canvas.height * ratio + 'px';
  }
  const resize = new ResizeObserver(() => {
    if (!closed && scale === 'shrink') fit(scale);
  });
  resize.observe(viewport);
  function send(data:Uint8Array) {
    if (!closed && ws.readyState === WebSocket.OPEN) {
      if (ws.bufferedAmount > 65536) return failed(false);
      ws.send(data);
    }
  }
  function close() {
    if (closed) return;
    resize.disconnect();
    // Release keys before the closing handshake. During backpressure, let
    // guest EOF release them instead of recursing into failed() via send().
    const active = control;
    control = undefined;
    if (ws.bufferedAmount > 65536) closed = true;
    active?.close();
    closed = true;
    output?.stop();
    ws.close(1000);
    viewport.remove();
  }
  function failed(unsupported:boolean) {
    if (closed) return;
    close();
    lost(unsupported);
  }
  function drawn() {
    if (closed) return;
    if (!shown) {
      shown = true;
      control = attachControls(canvas,send);
      ready();
    }
    const ack = new Uint8Array(16);
    ack[0] = 5;
    send(ack);
  }
  // Cursor state can arrive while the initial keyframe is being decoded.
  let shape:ReturnType<typeof readDisplayRecord> | undefined;
  let position:ReturnType<typeof readDisplayRecord> | undefined;
  function syncCursor() {
    if (!control) return;
    if (shape) {
      control.cursor(shape.x,shape.y,shape.w,shape.h,shape.payload);
      shape = undefined;
    }
    if (position) {
      control.position(position.x,position.y);
      position = undefined;
    }
  }
  ws.onmessage = event => {
    if (closed) return;
    try {
      const item = readDisplayRecord(event.data);
      const {kind,x,y,w,h} = item;
      if (!output) {
        if (kind !== 0) return failed(false);
        if (typeof VideoDecoder !== 'function') return failed(true);
        canvas.width=w;
        canvas.height=h;
        fit(scale);
        output = painter(canvas,()=>{drawn(); syncCursor();},()=>failed(true));
      } else if (kind === 4) {
        shape = item;
        syncCursor();
      } else if (kind === 5 && x < canvas.width && y < canvas.height) {
        position = item;
        syncCursor();
      } else if (shown ? kind === 6 || (kind >= 1 && kind <= 3)
                       : kind === 2 && w === canvas.width && h === canvas.height) {
        output.paint(item);
      } else failed(false);
    } catch { failed(false); }
  };
  ws.onclose = ws.onerror = () => failed(false);
  return {fit, close, requestWindowClose: () => control?.requestWindowClose()};
}
