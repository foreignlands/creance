// CD/1 is an ordered binary stream. One acknowledged rectangle at a time
// keeps asynchronous WebCodecs output ordered with synchronous RGBA tiles.
const cap = 16 * 1024 * 1024;

function check(condition: unknown): asserts condition {
  if (!condition) throw Error('Invalid desktop record');
}

export function readDisplayRecord(data: ArrayBuffer) {
  check(data instanceof ArrayBuffer && data.byteLength >= 16 && data.byteLength <= cap + 16);
  const view = new DataView(data);
  check(view.getUint16(0) === 0x4344 && view.getUint8(2) === 1);
  const kind = view.getUint8(3);
  const x = view.getUint16(4), y = view.getUint16(6);
  const w = view.getUint16(8), h = view.getUint16(10);
  const size = view.getUint32(12);
  check(size === data.byteLength - 16 && w <= 4096 && h <= 2304);
  switch (kind) {
    case 0: check(!x && !y && !size && w >= 64 && h >= 64); break;
    case 1: check(size && size <= 65536 && size === w * h * 4); break;
    case 2:
    case 3: check(size > 4 && w >= 64 && h >= 64); break;
    case 4: check(w <= 256 && h <= 256 && x < w && y < h && size === w * h * 4); break;
    case 5: check(!w && !h && !size); break;
    case 6: {
      check(w && size > 6 && size <= 65536 && (size-6)%5 === 0);
      const dy = view.getInt16(16), top = view.getUint16(18), rows = view.getUint16(20);
      check(rows > 0 && rows < h && top <= rows && rows * w <= 131072);
      check(dy !== 0 && top + dy >= 0 && dy <= rows - top);
      let total = 0;
      for (let i = 22; i < data.byteLength; i += 5) {
        const count = view.getUint16(i);
        check(count > 0);
        total += count;
      }
      check(total === rows * w);
      break;
    }
    default: throw Error('Unknown desktop record');
  }
  return {kind, x, y, w, h, payload: new Uint8Array(data,16)};
}

export function painter(canvas: HTMLCanvasElement, ack: () => void, error: () => void) {
  const ctx = canvas.getContext('2d', {alpha:false});
  check(ctx);
  let decoder: VideoDecoder | undefined;
  let pending = false, stamp = 0;
  let left = 0, top = 0, width = 0, height = 0;
  function stop() {
    if (decoder && decoder.state !== 'closed') decoder.close();
    decoder = undefined;
  }
  function paint({kind,x,y,w,h,payload}: ReturnType<typeof readDisplayRecord>) {
    check(!pending && x + w <= canvas.width && y + h <= canvas.height);
    if (kind === 6) {
      // drawImage snapshots overlapping source pixels. Restore exposed bands
      // before acknowledging so no intermediate image becomes a reference.
      const offsets = new DataView(payload.buffer, payload.byteOffset);
      const dy = offsets.getInt16(0), top = offsets.getUint16(2);
      const rows = offsets.getUint16(4);
      const pixels = new Uint8ClampedArray(w * rows * 4);
      for (let i = 6, j = 0; i < payload.length; i += 5) {
        const end = j + 4 * offsets.getUint16(i);
        while (j < end) {
          pixels[j++] = payload[i+2];
          pixels[j++] = payload[i+3];
          pixels[j++] = payload[i+4];
          pixels[j++] = 255;
        }
      }
      const bands = new ImageData(pixels,w,rows);
      ctx!.drawImage(canvas, x,y+top+dy,w,h-rows, x,y+top,w,h-rows);
      if (top) ctx!.putImageData(bands,x,y,0,0,w,top);
      if (top < rows) ctx!.putImageData(bands,x,y+h-rows,0,top,w,rows-top);
      ack();
      return;
    }
    if (kind === 1) {
      const pixels = new Uint8ClampedArray(payload.buffer,payload.byteOffset,payload.byteLength);
      ctx!.putImageData(new ImageData(pixels,w,h),x,y);
      ack();
      return;
    }
    if (kind === 2 && (!decoder || w !== width || h !== height)) {
      stop();
      // libx264rgb emits an Annex B SPS with profile, constraints and level.
      check(payload.length > 8 && new DataView(payload.buffer,payload.byteOffset).getUint32(0) === 1
        && (payload[4] & 31) === 7 && payload[5] === 244);
      const codec = 'avc1.' + Array.from(payload.slice(5,8), n=>n.toString(16).padStart(2,'0')).join('').toUpperCase();
      const active:VideoDecoder = new VideoDecoder({
        error: () => { if (decoder === active) error(); },
        output(frame) {
          try {
            if (decoder !== active) return;
            check(pending && frame.displayWidth === width && frame.displayHeight === height);
            ctx!.drawImage(frame,left,top);
            pending = false;
            ack();
          } catch { error(); } finally { frame.close(); }
        },
      });
      decoder = active;
      width = w; height = h;
      decoder.configure({codec, codedWidth:w, codedHeight:h, optimizeForLatency:true});
    }
    check(decoder && w === width && h === height && (kind === 2 || kind === 3));
    left = x; top = y; pending = true;
    decoder.decode(new EncodedVideoChunk({type:kind === 2 ? 'key' : 'delta',timestamp:++stamp * 16667,data:payload}));
  }
  return {paint, stop};
}
