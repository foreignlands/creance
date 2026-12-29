// KeyboardEvent.code names are physical positions. Numbers are Linux input-event-codes.h,
// not DOM keyCode values and not X11 keycodes (the guest applies the X11 offset).
const keys = new Map<string, number>();
function row(first: number, names: string) {
  names.split(' ').forEach((name, i) => keys.set(name, first + i));
}
row(1, 'Escape Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab');
row(16, 'KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Enter ControlLeft');
row(30, 'KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Backquote ShiftLeft Backslash');
row(44, 'KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight NumpadMultiply AltLeft Space CapsLock');
row(59, 'F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 NumLock ScrollLock');
row(71, 'Numpad7 Numpad8 Numpad9 NumpadSubtract Numpad4 Numpad5 Numpad6 NumpadAdd Numpad1 Numpad2 Numpad3 Numpad0 NumpadDecimal');
row(85, 'Lang5 IntlBackslash F11 F12 IntlRo Lang3 Lang4 Convert KanaMode NonConvert');
row(96, 'NumpadEnter ControlRight NumpadDivide PrintScreen AltRight');
row(102, 'Home ArrowUp PageUp ArrowLeft ArrowRight End ArrowDown PageDown Insert Delete');
row(117, 'NumpadEqual');
row(119, 'Pause');
row(121, 'NumpadComma Lang1 Lang2 IntlYen MetaLeft MetaRight ContextMenu');
row(183, 'F13 F14 F15 F16 F17 F18 F19 F20 F21 F22 F23 F24');

function frame(type: number, flags = 0) {
  const data = new DataView(new ArrayBuffer(16));
  data.setUint8(0, type);
  data.setUint8(1, flags);
  return data;
}

export function attachControls(canvas: HTMLCanvasElement, send: (packet: Uint8Array) => void) {
  const parent = canvas.parentElement!;
  const doc = canvas.ownerDocument;
  const win = doc.defaultView!;
  const hidden = () => doc.hidden || win.frameElement?.hasAttribute('hidden');
  const events = new AbortController();
  const { signal } = events;
  const oldCursor = canvas.style.cursor, oldTouch = canvas.style.touchAction;
  canvas.style.touchAction = 'none';

  // Only the dedicated editor and canvas accept keys. Never intercept the toolbar.
  const ime = doc.createElement('textarea');
  ime.setAttribute('aria-label', '来宾键盘输入');
  ime.tabIndex = -1;
  ime.autocomplete = 'off';
  ime.spellcheck = false;
  ime.style.cssText = 'position:absolute;left:0;top:0;width:1px;height:1px;opacity:0;pointer-events:none;resize:none;border:0;padding:0';
  // CSS transforms expand scrollable overflow. Clip the cursor at the guest's
  // edges without changing the viewport's size or intercepting its events.
  const layer = doc.createElement('div');
  layer.style.cssText = 'position:absolute;left:0;top:0;overflow:hidden;overflow:clip;pointer-events:none';
  const sprite = doc.createElement('canvas');
  sprite.hidden = true;
  sprite.setAttribute('aria-hidden', 'true');
  sprite.style.cssText = 'position:absolute;left:0;top:0;pointer-events:none;transform-origin:0 0';
  layer.append(sprite);
  parent.append(ime, layer);
  const focus = () => ime.focus({ preventScroll: true });
  if (!hidden()) focus();

  const held = new Set<number>();
  let buttons = 0, captured: number | undefined;
  let composing = false, hasMappings = false;
  let wheelX = 0, wheelY = 0;
  const emit = (data: DataView) => send(new Uint8Array(data.buffer));
  function reset() {
    const active = held.size || buttons || hasMappings;
    hasMappings = false;
    held.clear();
    buttons = wheelX = wheelY = 0;
    composing = false;
    ime.value = '';
    const id = captured;
    captured = undefined;
    if (id !== undefined && canvas.hasPointerCapture(id)) canvas.releasePointerCapture(id);
    if (active) emit(frame(3));
  }

  function emitKey(code: number, down: boolean) {
    const data = frame(1, down ? 1 : 0);
    data.setUint16(2, code);
    emit(data);
  }

  function physicalKey(e: KeyboardEvent) {
    const down = e.type === 'keydown';
    const code = keys.get(e.code);
    if (!code || hidden()) return;
    if (down && (composing || e.isComposing || e.keyCode === 229 || e.key === 'Process')) return;
    if (!down && !held.has(code)) return;
    e.preventDefault();
    e.stopPropagation();
    if (down) {
      if (e.repeat || held.has(code)) return; // The guest X server owns repeat.
      held.add(code);
      if (code >= 183) hasMappings = true; // F13–F24 borrow temporary X11 slots.
    } else held.delete(code);
    emitKey(code, down);
  }

  // Host window managers can consume Alt+F4 before WebKit sees it.
  function requestWindowClose() {
    if (hidden() || signal.aborted) return;
    reset();
    const alt = keys.get('AltLeft')!, f4 = keys.get('F4')!;
    emitKey(alt, true);
    emitKey(f4, true);
    emitKey(f4, false);
    emitKey(alt, false);
    if (!signal.aborted) focus();
  }

  function commit(value: string) {
    if (!value || hidden()) return;
    if (held.size || buttons) reset();
    for (const char of value) {
      const cp = char.codePointAt(0)!;
      if (cp < 32 || (cp >= 127 && cp < 160) || (cp >= 0xd800 && cp <= 0xdfff)) continue;
      const data = frame(4);
      data.setUint32(4, cp);
      hasMappings = true;
      emit(data);
    }
  }
  for (const el of [canvas, ime] as HTMLElement[]) {
    el.addEventListener('keydown', physicalKey, { signal });
    el.addEventListener('keyup', physicalKey, { signal });
    el.addEventListener('blur', reset, { signal });
    for (const event of ['paste', 'drop', 'dragover', 'contextmenu', 'auxclick']) {
      el.addEventListener(event, e => e.preventDefault(), { signal });
    }
  }
  ime.addEventListener('compositionstart', () => { composing = true; }, { signal });
  // WebKitGTK can commit without preedit. Forward the final string, never the
  // associated insertFromComposition input or individual preedit keystrokes.
  ime.addEventListener('compositionend', e => {
    composing = false;
    commit(e.data);
    ime.value = '';
  }, { signal });
  ime.addEventListener('input', e => {
    const input = e as InputEvent;
    if (composing || input.isComposing) return;
    if (input.inputType === 'insertText' && input.data) commit(input.data);
    ime.value = '';
  }, { signal });

  // Shape changes redraw a tiny independent bitmap. Position updates only
  // translate that layer, including guest-initiated warps with no video damage.
  let hotX = 0, hotY = 0, px = 0, py = 0;
  let sx = 1, sy = 1;
  function position(x: number, y: number) {
    px = x;
    py = y;
    sprite.style.transform = `translate(${(px - hotX) * sx}px, ${(py - hotY) * sy}px) scale(${sx}, ${sy})`;
  }
  function place() {
    if (sprite.hidden || !canvas.width || !canvas.height) return;
    const r = canvas.getBoundingClientRect();
    if (!r.width || !r.height) return;
    const box = parent.getBoundingClientRect();
    layer.style.left = `${r.left - box.left + parent.scrollLeft - parent.clientLeft}px`;
    layer.style.top = `${r.top - box.top + parent.scrollTop - parent.clientTop}px`;
    layer.style.width = `${r.width}px`;
    layer.style.height = `${r.height}px`;
    sx = r.width / canvas.width;
    sy = r.height / canvas.height;
    position(px, py);
  }
  const resize = typeof ResizeObserver === 'function' ? new ResizeObserver(place) : undefined;
  resize?.observe(canvas);
  resize?.observe(parent);
  function cursor(x: number, y: number, width: number, height: number, rgba: Uint8Array) {
    if (width <= 0 || height <= 0 || width > 256 || height > 256 || rgba.length !== width * height * 4 ||
        x < 0 || y < 0 || x >= width || y >= height) return;
    const ctx = sprite.getContext('2d');
    if (!ctx) return;
    sprite.width = width;
    sprite.height = height;
    const image = ctx.createImageData(width, height);
    image.data.set(rgba);
    ctx.putImageData(image, 0, 0);
    hotX = x;
    hotY = y;
    sprite.hidden = false;
    canvas.style.cursor = 'none';
    place();
  }
  function point(e: MouseEvent, dx = 0, dy = 0) {
    const r = canvas.getBoundingClientRect();
    if (!r.width || !r.height || !canvas.width || !canvas.height) {
      reset();
      return;
    }
    const x = Math.min(canvas.width - 1, Math.max(0, Math.floor((e.clientX - r.left) * canvas.width / r.width)));
    const y = Math.min(canvas.height - 1, Math.max(0, Math.floor((e.clientY - r.top) * canvas.height / r.height)));
    const data = frame(2, buttons);
    data.setUint16(2, x);
    data.setUint16(4, y);
    data.setInt16(6, dx);
    data.setInt16(8, dy);
    emit(data);
    position(x, y);
  }
  for (const type of ['pointerdown', 'pointermove', 'pointerup'] as const) {
    canvas.addEventListener(type, e => {
      if (hidden() || (captured !== undefined && captured !== e.pointerId)) return;
      e.preventDefault();
      if (type === 'pointerdown') {
        focus();
        try { canvas.setPointerCapture(e.pointerId); } catch { /* Pointer no longer active. */ }
        captured = e.pointerId;
      }
      // DOM buttons uses 2 for right, 4 for middle. Chords arrive on pointermove.
      const mask = type === 'pointerup' || captured === undefined ? 0 : e.buttons;
      buttons = (mask & 25) | ((mask & 2) << 1) | ((mask & 4) >> 1);
      if (!buttons) captured = undefined;
      point(e);
    }, { signal });
  }
  for (const type of ['pointercancel', 'lostpointercapture'] as const) {
    canvas.addEventListener(type, e => { if (e.pointerId === captured) reset(); }, { signal });
  }
  canvas.addEventListener('wheel', e => {
    e.preventDefault();
    if (hidden()) return;
    const factor = e.deltaMode === 0 ? 1 / 40 : e.deltaMode === 1 ? 1 : 8;
    wheelX += e.deltaX * factor;
    wheelY += e.deltaY * factor;
    const dx = Math.trunc(wheelX), dy = Math.trunc(wheelY);
    wheelX -= dx;
    wheelY -= dy;
    if (dx || dy) point(e, Math.max(-8, Math.min(8, dx)), Math.max(-8, Math.min(8, dy)));
  }, { signal, passive: false });
  // Hiding the iframe does not fire document.visibilitychange.
  win.addEventListener('creance-pane-change', () => {
    if (hidden()) reset();
    else focus();
  }, { signal });
  doc.addEventListener('visibilitychange', () => { if (hidden()) reset(); }, { signal });
  win.addEventListener('blur', reset, { signal });
  win.addEventListener('pagehide', reset, { signal });
  function close() {
    if (signal.aborted) return;
    events.abort();
    resize?.disconnect();
    ime.remove();
    layer.remove();
    canvas.style.cursor = oldCursor;
    canvas.style.touchAction = oldTouch;
    reset();
  }
  return { cursor, position, requestWindowClose, close };
}
