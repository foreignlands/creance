#include "input.h"
#include <X11/XKBlib.h>
#include <X11/extensions/XTest.h>
#include <X11/keysym.h>
#include <stdint.h>
#include <string.h>

/* Guest X server only. Never touch host keyboard settings or clipboard. */
typedef struct {
    Display *d;
    int lo, hi, width, height, nbuttons;
    unsigned buttons;
    KeyCode pressed[195];
    KeySym borrowed[256];
    int next;
} Input;
static Input in;
static const unsigned char physical_buttons[5]={1,2,3,8,9};

static unsigned read16(const unsigned char *p) {
    return (unsigned)p[0]<<8 | p[1];
}

static int allowed(unsigned k) {
    return (k>=1 && k<=83) || (k>=85 && k<=100) || (k>=102 && k<=111)
        || k==117 || k==119 || (k>=121 && k<=127) || (k>=183 && k<=194);
}

static int is_zero(const unsigned char *p, size_t n) {
    static const unsigned char zeros[16]={0};
    return !memcmp(p,zeros,n);
}

static int row_matches(const KeySym *row,int n,KeySym owned) {
    if (row[0]!=owned) return 0;
    for (int j=1;j<n;j++) if (row[j] && row[j]!=owned) return 0;
    return 1;
}

/* Atomically claim or recycle a non-physical, unassigned, non-modifier key.
 * Restore only empty slots whose current symbols still belong to us. Never
 * remap the user's ordinary keyboard, including otherwise blank evdev keys.
 * Use a rotating pool because applications process MappingNotify asynchronously. */
static KeyCode map_symbol(KeySym sym) {
    Display *d=in.d;
    char down[32];
    int width,chosen=0;
    XGrabServer(d);
    XQueryKeymap(d,down);
    XModifierKeymap *mods=XGetModifierMapping(d);
    KeySym *rows=XGetKeyboardMapping(d,in.lo,in.hi-in.lo+1,&width);
    if (!mods || !rows || width<=0) goto out;
    for (int i=0;i<=in.hi-in.lo;++i) {
        int c=in.lo+(in.next-in.lo+i)%(in.hi-in.lo+1);
        KeySym *row=rows+(c-in.lo)*width;
        if (in.borrowed[c] && !row_matches(row,width,in.borrowed[c])) in.borrowed[c]=0;
        if (!sym) {
            if (in.borrowed[c] && !memchr(mods->modifiermap,c,8*mods->max_keypermod)) {
                KeySym empty=NoSymbol;
                XChangeKeyboardMapping(d,c,1,&empty,1);
            }
            in.borrowed[c]=0;
            continue;
        }
        if (c<=8 || allowed(c-8) || (down[c>>3]&(1<<(c&7))) ||
            memchr(mods->modifiermap,c,8*mods->max_keypermod)) continue;
        if (in.borrowed[c]==sym) { chosen=c; break; }
        if (!chosen && (in.borrowed[c] || row_matches(row,width,NoSymbol))) chosen=c;
    }
    if (chosen && in.borrowed[chosen]!=sym) {
        KeySym pair[]={sym,sym};
        XChangeKeyboardMapping(d,chosen,2,pair,1);
        in.borrowed[chosen]=sym;
        in.next=chosen==in.hi ? in.lo : chosen+1;
    }
out:
    if (rows) XFree(rows);
    if (mods) XFreeModifiermap(mods);
    XUngrabServer(d);
    return (KeyCode)chosen;
}

static int key(unsigned k,unsigned down) {
    if (!allowed(k) || down>1) return 0;
    if (!!in.pressed[k]==down) return 1; /* let the X server generate repeats */
    KeyCode code=in.pressed[k];
    if (down) {
        /* evdev F13–F24 often have XF86 media/tool actions in XKB. */
        code=k<183 ? (KeyCode)(k+8) : map_symbol(XK_F13+k-183);
        if (!code || code<in.lo || code>in.hi) return 0;
        /* Release only transitions we generated, not a pre-held shared key. */
        char held[32];
        XQueryKeymap(in.d,held);
        if (held[code>>3]&(1<<(code&7))) return 1;
    }
    if (!XTestFakeKeyEvent(in.d,code,down,CurrentTime)) return 0;
    in.pressed[k]=down ? code : 0;
    return 1;
}

static int text(uint32_t scalar) {
    if (scalar<0x20 || (scalar>=0x7f && scalar<=0x9f)
        || (scalar>=0xd800 && scalar<=0xdfff) || scalar>0x10ffff) return 0;
    XkbStateRec state;
    if (XkbGetState(in.d,XkbUseCoreKbd,&state)!=Success ||
        state.base_mods || state.latched_mods) return 0;
    KeyCode code=map_symbol(scalar<=0xff ? scalar : 0x01000000u|scalar);
    /* X11 delivers keycodes, not text. Allow applications to process the
     * mapping before reusing the same slot in a long commit. XTEST delays this
     * connection only, never the X server or the physical keyboard path. */
    return code && XTestFakeKeyEvent(in.d,code,True,CurrentTime)
        && XTestFakeKeyEvent(in.d,code,False,5);
}

static int buttons(unsigned mask) {
    if (mask & ~in.buttons & 7u) {
        Window root,child;
        int rx,ry,wx,wy;
        unsigned state;
        if (!XQueryPointer(in.d,DefaultRootWindow(in.d),&root,&child,
                           &rx,&ry,&wx,&wy,&state)) return 0;
        mask &= ~(((state>>8)&7u) & ~in.buttons);
    }
    for (unsigned i=0;i<5;++i) {
        unsigned bit=1u<<i;
        if (!((in.buttons^mask)&bit)) continue;
        if (!XTestFakeButtonEvent(in.d,physical_buttons[i],!!(mask&bit),CurrentTime)) return 0;
        in.buttons^=bit;
    }
    return 1;
}

static int wheel(int steps,unsigned neg,unsigned pos) {
    unsigned button=steps<0 ? neg : pos;
    if (steps<0) steps=-steps;
    while (steps--) {
        if (!XTestFakeButtonEvent(in.d,button,True,CurrentTime) ||
            !XTestFakeButtonEvent(in.d,button,False,CurrentTime)) return 0;
    }
    return 1;
}

static int pointer(const unsigned char *p) {
    unsigned mask=p[1];
    int x=read16(p+2),y=read16(p+4),dx=(int16_t)read16(p+6),dy=(int16_t)read16(p+8);
    if (mask>31 || x>=in.width || y>=in.height || dx < -8 || dx>8 || dy < -8 || dy>8 ||
        (dx && in.nbuttons<7) || (dy && in.nbuttons<5) ||
        ((mask&8) && in.nbuttons<8) || ((mask&16) && in.nbuttons<9)) return 0;
    return XTestFakeMotionEvent(in.d,DefaultScreen(in.d),x,y,CurrentTime)
        && buttons(mask) && wheel(dx,6,7) && wheel(dy,4,5);
}

static void reset(void) {
    buttons(0);
    for (unsigned k=1;k<sizeof in.pressed/sizeof *in.pressed;++k)
        if (in.pressed[k]) key(k,0);
    for (int c=in.lo;c<=in.hi;++c)
        if (in.borrowed[c]) { map_symbol(0); break; }
    XFlush(in.d);
}

int input_init(Display *d) {
    int e,b,v,r,lo,hi;
    if (!d || in.d || !XTestQueryExtension(d,&e,&b,&v,&r)) return 0;
    XDisplayKeycodes(d,&lo,&hi);
    int screen=DefaultScreen(d);
    unsigned char map[256];
    int nbuttons=XGetPointerMapping(d,map,sizeof map);
    if (lo<8 || hi>255 || lo>9 || hi<135 || nbuttons<3) return 0;
    in=(Input){.d=d,.lo=lo,.hi=hi,.next=lo,.nbuttons=nbuttons,
               .width=DisplayWidth(d,screen),.height=DisplayHeight(d,screen)};
    return 1;
}

int input_apply(const unsigned char p[16]) {
    if (!p || !in.d) return 0;
    int ok=0;
    switch (p[0]) {
    case 1: ok=is_zero(p+4,12) && key(read16(p+2),p[1]); break;
    case 2: ok=is_zero(p+10,6) && pointer(p); break;
    case 3: if (!is_zero(p+1,15)) return 0; reset(); return 1;
    case 4: ok=is_zero(p+1,3) && is_zero(p+8,8) &&
               text(((uint32_t)read16(p+4)<<16)|read16(p+6)); break;
    }
    XFlush(in.d);
    return ok;
}

void input_release(void) {
    if (!in.d) return;
    reset();
    in=(Input){0};
}
