import { test } from 'vitest';
import assert from 'node:assert/strict';
import { attachControls } from './controls';

function fixture() {
  const packets: number[][] = [];
  const window = new EventTarget();
  const document = Object.assign(new EventTarget(), {
    hidden: false, defaultView: window, createElement: (name: string) => new Element(name)
  });
  class Element extends EventTarget {
    ownerDocument = document;
    parentElement: Element | null = null;
    children: Element[] = [];
    width = 1920; height = 1080;
    style: Record<string,string> = {}; value = ''; tabIndex = -1;
    hidden = false; focused = false; capture = -1; scrollLeft = 0; scrollTop = 0; clientLeft = 0; clientTop = 0;
    rect = { left: -30, top: 25, width: 960, height: 540 };
    constructor(public name: string){super()}
    getBoundingClientRect() {return this.rect}
    setPointerCapture(i: number) { this.capture=i }
    releasePointerCapture(i: number) { if (i===this.capture) this.capture=-1 }
    hasPointerCapture(i: number) { return i===this.capture }
    setAttribute() {}
    focus() { this.focused=true }
    append(...els: Element[]) {for(const e of els){e.parentElement=this;this.children.push(e)}}
    remove() { if (this.parentElement) this.parentElement.children = this.parentElement.children.filter(e => e!==this) }
    getContext() {return {createImageData:(w:number,h:number)=>({data:new Uint8Array(w*h*4)}),putImageData(){}}}
  }
  const parent = new Element('div'), canvas = new Element('canvas');
  parent.append(canvas);
  const controller=attachControls(canvas as unknown as HTMLCanvasElement, p=>{
    assert.equal(p.length,16);
    packets.push(Array.from(p));
  });
  const ime=parent.children.find(c=>c.name==='textarea')!;
  assert.ok(ime.focused);
  const event=(type:string, extra:object={}, target:EventTarget=canvas)=>
    target.dispatchEvent(Object.assign(new Event(type,{cancelable:true}),extra));
  const key=(type:string,code:string,extra:object={})=>event(type,{code,...extra},ime);
  const pointer=(type:string,buttons:number,extra:object={})=>
    event(type,{pointerId:9,isPrimary:true,clientX:450,clientY:295,buttons,...extra});
  return {canvas,ime,controller,window,document,packets,parent,event,key,pointer};
}

test('window close releases prior input and sends one balanced Alt+F4 to the visible guest',()=>{
 const f=fixture();
 f.key('keydown','ControlLeft');
 f.controller.requestWindowClose();
 assert.deepEqual(f.packets.splice(0).map(p=>p.slice(0,4)),[
   [1,1,0,29],[3,0,0,0],[1,1,0,56],[1,1,0,62],[1,0,0,62],[1,0,0,56],
 ]);
 f.key('keyup','ControlLeft');
 f.document.hidden=true;
 f.controller.requestWindowClose();
 f.document.hidden=false;
 f.controller.close();
 f.controller.requestWindowClose();
 assert.equal(f.packets.length,0);
});

test('physical keyboard maps evdev positions, distinguishes sided modifiers, keypad, navigation, functions and repeats',()=>{
 const f=fixture();
 for(const [code,n] of Object.entries({KeyX:45, KeyA:30, Digit0:11,Escape:1,IntlBackslash:86, Backquote:41, Enter:28,NumpadEnter:96,Tab:15,Backspace:14,Delete:111,ArrowUp:103,Home:102,End:107,PageDown:109,NumpadAdd:78,F1:59,F12:88,F24:194,ControlLeft:29,ControlRight:97,ShiftRight:54,AltRight:100,MetaLeft:125,ContextMenu:127})){
   assert.equal(f.key('keydown',code),false);
   f.key('keydown',code,{repeat:true});
   f.key('keyup',code);f.key('keyup',code);
   assert.deepEqual(f.packets.splice(0).map(p=>p.slice(0,4)),[[1,1,0,n],[1,0,0,n]]);
 }
 f.key('keydown','Power');f.key('keydown','__proto__');
 assert.equal(f.packets.length,0);
 f.key('keydown','ControlLeft');f.key('keydown','KeyC');f.key('keyup','KeyC');f.key('keyup','ControlLeft');
 assert.deepEqual(f.packets.map(p=>p.slice(0,4)),[[1,1,0,29],[1,1,0,46],[1,0,0,46],[1,0,0,29]]);
});

test('IME omits preedit and 229, commits complete code points once including GTK no-preedit, blocks paste',()=>{
 const f=fixture();
 f.key('keydown','KeyN',{keyCode:229});
 f.event('compositionstart',{},f.ime);f.key('keydown','KeyI',{isComposing:true});
 f.event('input',{isComposing:true,inputType:'insertCompositionText',data:'ni'},f.ime);
 f.event('compositionend',{data:'你🚀'},f.ime);
 f.event('input',{inputType:'insertFromComposition',data:'你🚀'},f.ime);
 f.event('compositionend',{data:'好'},f.ime);
 f.event('input',{inputType:'insertFromComposition',data:'好'},f.ime);
 f.event('input',{inputType:'insertText',data:'𝄞\u0000\u0080\ud800'},f.ime);
 assert.equal(f.event('paste',{},f.ime),false);
 f.event('input',{inputType:'insertFromPaste',data:'SECRET'},f.ime);
 assert.deepEqual(f.packets.map(p=>p.slice(0,8)),[...'你🚀好𝄞'].map(c=>[4,0,0,0,0,c.codePointAt(0)!>>16,(c.codePointAt(0)!>>8)&255,c.codePointAt(0)!&255]));
});

test('scaled and scrolled pointer, chords, clamped drag, wheel and guest warp',()=>{
 const f=fixture();
 f.pointer('pointerdown',2);
 assert.equal(f.canvas.capture,9);
 f.pointer('pointermove',3);
 f.pointer('pointermove',4,{clientX:-40,clientY:700});
 f.pointer('pointerup',0);
 assert.deepEqual(f.packets.map(p=>p.slice(0,6)),[[2,4,3,192,2,28],[2,5,3,192,2,28],[2,2,0,0,4,55],[2,0,3,192,2,28]]);
 f.event('wheel',{clientX:450,clientY:295,buttons:0,deltaX:-1,deltaY:2,deltaMode:1});
 assert.deepEqual(f.packets.at(-1)!.slice(6,10),[255,255,0,2]);
 f.controller.cursor(1,2,2,3,new Uint8Array(24));f.controller.position(101,102);
 assert.equal(f.canvas.style.cursor,'none');
 const layer=f.parent.children.find(c=>c.name==='div')!;
 assert.match(layer.style.cssText,/overflow:clip/);
 assert.equal(layer.style.width,'960px');
 assert.equal(layer.style.height,'540px');
 assert.match(layer.children[0].style.transform,/50px,\s*50px/);
 f.controller.close();
 assert.equal(f.parent.children.length,1);
});

test('blur, pointercancel, hidden page and disconnect reset pressed keys and buttons, no listeners after close',()=>{
 const f=fixture();
 f.key('keydown','AltLeft');f.event('blur',{},f.window);
 f.pointer('pointerdown',1);f.pointer('pointercancel',0);
 f.key('keydown','ControlRight');f.document.hidden=true;f.event('visibilitychange',{},f.document);
 f.document.hidden=false;f.key('keydown','KeyD');f.controller.close();
 const count=f.packets.length;
 assert.equal(f.packets.filter(p=>p[0]===3).length,4);
 f.pointer('pointermove',1);f.key('keydown','KeyA');f.controller.close();
 assert.equal(f.packets.length,count);
});

test('text-only sessions restore guest transient mappings on blur or close exactly once',()=>{
 const f=fixture();
 f.event('compositionend',{data:'林'},f.ime);
 f.event('blur',{},f.ime);
 f.event('blur',{},f.window);
 f.event('compositionend',{data:'木'},f.ime);
 f.controller.close();
 assert.deepEqual(f.packets.map(p=>p[0]),[4,3,4,3]);
});

test('CSS-hidden panes release held keys immediately and ignore late key and pointer events',()=>{
 const f=fixture();
 let hidden=false;
 Object.assign(f.window,{frameElement:{hasAttribute:(name:string)=>hidden&&name==='hidden'}});
 f.key('keydown','KeyA');
 hidden=true; f.event('creance-pane-change',{},f.window);
 f.key('keyup','KeyA'); f.key('keydown','KeyS'); f.pointer('pointerdown',1);
 f.event('compositionend',{data:'晚'},f.ime);
 hidden=false; f.event('creance-pane-change',{},f.window); f.key('keydown','KeyX');
 assert.deepEqual(f.packets.map(p=>p.slice(0,4)),[[1,1,0,30],[3,0,0,0],[1,1,0,45]]);
});

test('focus loss retires borrowed function-key mappings even after keyup',()=>{
 const f=fixture();
 f.key('keydown','F13');
 f.key('keyup','F13');
 f.event('blur',{},f.ime);
 assert.deepEqual(f.packets.map(p=>p[0]), [1,1,3]);
});
