import {it, expect} from 'vitest';
import {readDisplayRecord} from './media';

function packet(kind:number,w:number,h:number,size:number){
  const buf=new Uint8Array(16+size);
  buf.set([67,68,1,kind]);
  const dv=new DataView(buf.buffer);
  dv.setUint16(8,w);dv.setUint16(10,h);dv.setUint32(12,size);
  return buf.buffer;
}
it('rejects untrusted sizes, origins, corruption and unsolicited records before allocation',()=>{
  for(const b of [new ArrayBuffer(15),packet(0,65535,2160,0),packet(0,1,0,0),packet(1,8,8,8),packet(4,257,1,1028),packet(5,0,0,2),packet(7,0,0,0),packet(2,16,16,0)])expect(()=>readDisplayRecord(b)).toThrow();
  const data=packet(1,16,16,1024);
  for (const n of [0,1,2,15]) {
    const bad=data.slice(0);
    new Uint8Array(bad)[n]^=1;
    expect(()=>readDisplayRecord(bad)).toThrow();
  }
});
it('admits exact RGBA tiles and desktop geometry',()=>{
  expect(readDisplayRecord(packet(0,1920,1080,0)).w).toBe(1920);
  expect(readDisplayRecord(packet(1,16,16,1024)).payload.length).toBe(1024);
});

function scroll(dy: number, top: number, rows: number) {
  const buf = packet(6, 16, 20, 11);
  const data = new DataView(buf);
  data.setInt16(16, dy);
  data.setUint16(18, top);
  data.setUint16(20, rows);
  data.setUint16(22, rows * 16);
  return buf;
}
it('bounds scroll source, destination, and complete repair rows before painting', () => {
  expect(readDisplayRecord(scroll(3, 0, 3)).kind).toBe(6);
  expect(readDisplayRecord(scroll(-3, 3, 3)).kind).toBe(6);
  const short = scroll(3,0,3), long = scroll(3,0,3);
  new DataView(short).setUint16(22, 47);
  new DataView(long).setUint16(22, 49);
  for (const bad of [short,long,scroll(0,1,2),scroll(3,1,3),scroll(-3,2,3),scroll(1,7,3),scroll(1,2,20),
    packet(6,0,20,4),packet(6,16,20,3),packet(6,16,20,69),packet(6,4096,128,4 + 4096*33*4)]) {
    expect(() => readDisplayRecord(bad)).toThrow();
  }
});
