/* Standalone, disposable X11 server only. */
#include "input.h"
#include <assert.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <X11/keysym.h>
#include <X11/XKBlib.h>
#include <X11/extensions/XTest.h>

static Display *d;
static KeySym symbol(unsigned code) {
    int width; KeySym *row=XGetKeyboardMapping(d,code,1,&width);
    assert(width && row);
    KeySym result=row[0]; XFree(row); return result;
}
static int is_down(int key) {
    char map[32];
    XQueryKeymap(d,map);
    return (map[key>>3]>>(key&7))&1;
}
static int apply(const unsigned char *p) {
    int ok=input_apply(p);
    XSync(d,False);
    return ok;
}
#define send(...) apply((const unsigned char[16]){__VA_ARGS__})
static XEvent receive(int type) {
    XEvent e;
    assert(XCheckTypedEvent(d,type,&e));
    return e;
}
int main(void) {
    assert(getenv("CREANCE_INPUT_TEST") && !strcmp(getenv("CREANCE_INPUT_TEST"),"isolated"));
    assert(getenv("DISPLAY") && !strncmp(getenv("DISPLAY"),":",1));
    d=XOpenDisplay(NULL);
    assert(d);
    assert(!input_init(NULL));
    assert(input_init(d));
    Window root=DefaultRootWindow(d);
    Window win=XCreateSimpleWindow(d,root,0,0,1024,768,0,0,0);
    XSelectInput(d,win,KeyPressMask|KeyReleaseMask|ButtonPressMask|ButtonReleaseMask|PointerMotionMask);
    XMapWindow(d,win);
    XSetInputFocus(d,win,RevertToNone,CurrentTime);
    XSync(d,True);
    int n,lo,hi;
    XDisplayKeycodes(d,&lo,&hi);
    KeySym *before=XGetKeyboardMapping(d,lo,hi-lo+1,&n);
    assert(before);
    assert(!send(0));assert(!send(5));assert(!send(1,2,0,30));assert(!send(1,1,0,116));assert(!send(1,1,255,255));
    assert(!send(1,1,0,30,[15]=1));assert(!send(2,32));assert(!send(2,1,4,0));assert(!send(2,0,0,0,3,0));
    assert(!send(2,0,0,0,0,0,0,9));assert(!send(2,0,0,0,0,0,0,0,255,247));assert(!send(2,1,[10]=1));
    assert(!send(3,[1]=1));assert(!send(4,[7]=0x0a));assert(!send(4,[7]=0x7f));
    assert(!send(4,[6]=0xd8));assert(!send(4,[5]=0x11));assert(!send(4,[1]=1,[7]=65));
    assert(!send(4,[7]=65,[8]=1));assert(!XPending(d));
    assert(send(1,1,0,29));assert(send(1,1,0,30));assert(send(1,1,0,30));
    assert(is_down(37)&&is_down(38));
    assert(receive(KeyPress).xkey.keycode==37);
    XKeyEvent a=receive(KeyPress).xkey;assert(a.keycode==38&&(a.state&ControlMask));
    assert(!XPending(d));
    assert(!send(4,[6]=0x4e,[7]=0x2d)); /* don't dispatch IME with a hotkey held */
    assert(send(1,0,0,30));assert(send(1,0,0,30));assert(send(1,0,0,29));
    assert(receive(KeyRelease).xkey.keycode==38);assert(receive(KeyRelease).xkey.keycode==37);
    assert(!XPending(d));
    unsigned char keys[]={1,2,14,15,16,28,29,42,54,56,59,68,71,73,76,83,87,88,96,97,98,100,102,103,104,105,106,107,108,109,110,111,119,125,126,127};
    for(size_t i=0;i<sizeof keys;i++) {
        int k=keys[i];
        assert(send(1,1,0,k));assert(send(1,0,0,k));
        assert(receive(KeyPress).xkey.keycode==(unsigned)k+8);
        assert(receive(KeyRelease).xkey.keycode==(unsigned)k+8);
    }
    for(int k=183;k<=194;++k) {
        assert(send(1,1,0,k));
        unsigned code=receive(KeyPress).xkey.keycode;
        assert(symbol(code)==(KeySym)(XK_F13+k-183));
        assert(send(1,0,0,k));
        assert(receive(KeyRelease).xkey.keycode==code);
    }
    XSync(d,True);
    assert(send(2,1,0,0,0,0));
    assert(receive(ButtonPress).xbutton.button==1);
    assert(send(2,1,3,255,2,255));
    Window a1,b1;
    int rx,ry,wx,wy; unsigned mask;
    assert(XQueryPointer(d,win,&a1,&b1,&rx,&ry,&wx,&wy,&mask));
    assert((mask&Button1Mask)&&rx==1023&&ry==767);
    assert(send(2,0,3,255,2,255));assert(receive(ButtonRelease).xbutton.button==1);
    assert(send(2,6,0,12,0,23));assert(send(2,0,0,12,0,23));
    assert(receive(ButtonPress).xbutton.button==2);assert(receive(ButtonPress).xbutton.button==3);
    assert(receive(ButtonRelease).xbutton.button==2);assert(receive(ButtonRelease).xbutton.button==3);
    assert(send(2,0,0,8,0,7,255,255,0,2));
    assert(send(2,0,0,8,0,7,0,1,255,255));
    const int wheel[]={6,5,5,7,4};
    for(size_t i=0;i<sizeof wheel/sizeof *wheel;i++) {
        assert(receive(ButtonPress).xbutton.button==(unsigned)wheel[i]);
        assert(receive(ButtonRelease).xbutton.button==(unsigned)wheel[i]);
    }
    XTestFakeButtonEvent(d,1,True,CurrentTime);
    XTestFakeKeyEvent(d,50,True,CurrentTime);
    XSync(d,True);
    assert(send(1,1,0,42));
    assert(send(2,1,0,5,0,6)); assert(send(3));
    assert(is_down(50));
    assert(XQueryPointer(d,win,&a1,&b1,&rx,&ry,&wx,&wy,&mask) && (mask&Button1Mask));
    XTestFakeButtonEvent(d,1,False,CurrentTime);
    assert(send(1,1,0,29));assert(send(2,1,0,5,0,6));assert(send(3));
    assert(!is_down(37)&&is_down(50));
    assert(XQueryPointer(d,win,&a1,&b1,&rx,&ry,&wx,&wy,&mask)&&!(mask&Button1Mask));
    assert(!send(4,[6]=0x4e,[7]=0x2d));
    XTestFakeKeyEvent(d,50,False,CurrentTime);
    XSync(d,True);
    assert(send(4,[6]=0x4e,[7]=0x2d));
    XKeyEvent cjk=receive(KeyPress).xkey;
    assert(symbol(cjk.keycode)==0x01004e2d);
    assert(send(4,[5]=1,[6]=0xf6,[7]=0x42));
    XKeyEvent emoji=receive(KeyPress).xkey;
    assert(symbol(emoji.keycode)==0x0101f642);
    assert(send(1,1,0,56));
    input_release(); XSync(d,True);
    assert(!is_down(64));
    int m;
    KeySym *after=XGetKeyboardMapping(d,lo,hi-lo+1,&m);
    assert(after&&m==n&&!memcmp(before,after,n*(hi-lo+1)*sizeof(KeySym)));
    XFree(after);XFree(before);
    assert(input_init(d));
    assert(send(4,[6]=0x4e,[7]=0x2d));
    int key=receive(KeyPress).xkey.keycode;
    KeySym other=0x01004e00;
    XChangeKeyboardMapping(d,key,1,&other,1);
    XSync(d,True);
    input_release(); XSync(d,True);
    assert(symbol(key)==other);
    XCloseDisplay(d);
    puts("PASS physical keys, duplicate presses, modifiers, IME, pointer, drag, wheel, reset, disconnect, keymap ownership and invalid packets");
}
