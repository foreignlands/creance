import {it, expect, vi} from 'vitest';
import {painter, readDisplayRecord} from './media';

it('copies only the matched span and restores both edges before ACK', () => {
  const bytes = new Uint8Array(32);
  bytes.set([67,68,1,6,0,33,0,50,0,16,0,20,0,0,0,16]);
  // dy=-3, 3 rows at the top plus 1 at the bottom, distinct RGB bands.
  bytes.set([255,253,0,3,0,4,0,48,19,23,39,0,16,56,78,90],16);
  const calls: unknown[][] = [];
  const ctx = {
    drawImage(_: unknown, ...rect: number[]) { calls.push(['copy', ...rect]); },
    putImageData(data: ImageData, ...rect: number[]) {
      const start = rect[3] * data.width * 4;
      calls.push(['fill', ...rect, ...data.data.slice(start, start+4)]);
    },
  };
  const canvas = {width: 640, height: 480, getContext: () => ctx} as unknown as HTMLCanvasElement;
  vi.stubGlobal('ImageData', class {
    constructor(public data: Uint8ClampedArray, public width: number, public height: number) {}
  });
  try {
    painter(canvas, () => calls.push(['ack']), () => calls.push(['fail']))
      .paint(readDisplayRecord(bytes.buffer));
    expect(calls).toEqual([
      ['copy',33,50,16,16,33,53,16,16],
      ['fill',33,50,0,0,16,3,19,23,39,255],
      ['fill',33,66,0,3,16,1,56,78,90,255],
      ['ack'],
    ]);
  } finally {
    vi.unstubAllGlobals();
  }
});
