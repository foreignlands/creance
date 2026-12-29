// Creance's guest-only X11 endpoint. stdin and stdout belong to one SSH session.
// No network listener, clipboard, file transfer or guest-supplied HTML.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <X11/extensions/Xdamage.h>
#include <X11/extensions/Xfixes.h>
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>
#include <libavcodec/avcodec.h>
#include <libavutil/opt.h>
#include "input.h"

enum { GEOMETRY, TILE, KEY_FRAME, DELTA, CURSOR, POSITION, SCROLL };
enum { ACK = 5, MAX_CURSOR = 256, MAX_TILE = 16384 };
static Display *display;
static Window root;
static int width, height;
static XImage *image;
static AVCodecContext *encoder;
static AVFrame *frame;
static AVPacket *packet;
static int64_t pts;
static volatile sig_atomic_t stopped;
static void stop(int sig) { (void)sig; stopped = 1; }

static void fail(void) {
    fputs("creance-display: session ended\n", stderr);
    exit(1);
}
#define REQUIRE(ok) do { if (!(ok)) fail(); } while (0)

static void record(unsigned char kind, int x, int y, int w, int h,
                   const void *data, unsigned size) {
    REQUIRE(size <= 16u*1024*1024);
    unsigned char header[16] = {
        'C','D',1,kind, x>>8,x, y>>8,y, w>>8,w, h>>8,h,
        size>>24,size>>16,size>>8,size
    };
    REQUIRE(fwrite(header,1,16,stdout)==16);
    if (size) REQUIRE(fwrite(data,1,size,stdout)==size);
    REQUIRE(!fflush(stdout));
}

static void pointer_shape(void) {
    XFixesCursorImage *p = XFixesGetCursorImage(display);
    REQUIRE(p && p->width && p->height && p->width<=MAX_CURSOR && p->height<=MAX_CURSOR);
    unsigned char rgba[MAX_CURSOR*MAX_CURSOR*4];
    unsigned count = (unsigned)p->width*p->height;
    for (unsigned i=0; i<count; i++) {
        uint32_t v = p->pixels[i], a = v>>24;
        for (int c=0; c<3; c++) {
            unsigned channel = (v>>(16-8*c))&255;
            rgba[4*i+c] = a ? (channel*255+a/2)/a : 0;
        }
        rgba[4*i+3] = a;
    }
    record(CURSOR,p->xhot,p->yhot,p->width,p->height,rgba,4*count);
    XFree(p);
}

// A guest warp need not damage pixels. An absolute deadline ensures continuous
// damage, acknowledgements or key events cannot starve position updates.
static int64_t now_ms(void) {
    struct timespec t;
    REQUIRE(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void pointer_position(void) {
    static int last_x=-1,last_y=-1;
    Window r,child;
    int x,y,u,v;
    unsigned state;
    if (XQueryPointer(display,root,&r,&child,&x,&y,&u,&v,&state)
        && (x!=last_x || y!=last_y)) {
        record(POSITION,x,y,0,0,NULL,0);
        last_x=x; last_y=y;
    }
}

static void configure(int w,int h) {
    avcodec_free_context(&encoder);
    const AVCodec *codec=avcodec_find_encoder_by_name("libx264rgb");
    REQUIRE(codec && (encoder=avcodec_alloc_context3(codec)));
    encoder->width=w;
    encoder->height=h;
    encoder->pix_fmt=AV_PIX_FMT_BGR0;
    encoder->color_range=AVCOL_RANGE_JPEG;
    encoder->colorspace=AVCOL_SPC_RGB;
    encoder->time_base=(AVRational){1,60};
    encoder->framerate=(AVRational){60,1};
    encoder->max_b_frames=0;
    encoder->gop_size=120;
    encoder->thread_count=2;
    REQUIRE(av_opt_set(encoder->priv_data,"preset","ultrafast",0)==0);
    REQUIRE(av_opt_set(encoder->priv_data,"tune","zerolatency",0)==0);
    REQUIRE(av_opt_set(encoder->priv_data,"crf","0",0)==0);
    REQUIRE(avcodec_open2(encoder,codec,NULL)==0);
}
static void keep_segment(void *opaque,uint8_t *data) { (void)opaque; (void)data; }

// Compare only consecutive, identical damage rectangles. With one paint in
// flight the previous contents are acknowledged before this function runs.
// Use a small central probe to propose a shift, then verify every copied byte.
enum { MAX_REPAIR = 512 * 1024 };
static int find_scroll(const uint8_t *previous, const uint8_t *pixels,
                       int w, int h, int *top, int *bottom) {
    const int stride = 4*w, centre = h/2, probe = 16*stride;
    if (h < 128 || !memcmp(pixels+centre*stride, previous+centre*stride, probe)) return 0;
    for (int step = 1; step <= 128 && step <= h/4; ++step) {
        for (int dy = -step; dy <= step; dy += 2*step) {
            if (memcmp(pixels+centre*stride, previous+(centre+dy)*stride, probe)) continue;
            int first = centre, end = centre+16;
            while (first > 0 && first+dy > 0 &&
                   !memcmp(pixels+(first-1)*stride, previous+(first+dy-1)*stride, stride))
                --first;
            while (end < h && end+dy < h &&
                   !memcmp(pixels+end*stride, previous+(end+dy)*stride, stride))
                ++end;
            int repairs = first + h-end;
            if (repairs > h/4 || repairs*stride > MAX_REPAIR) return 0;
            *top = first;
            *bottom = h-end;
            return dy;
        }
    }
    return 0;
}

static void rgba(uint8_t *b, int count) {
    for (int i=0; i<count*4; i+=4) {
        uint8_t blue=b[i];
        b[i]=b[i+2]; b[i+2]=blue; b[i+3]=255;
    }
}

static int scroll_enabled;
static int scroll(int x, int y, int w, int h, const uint8_t *pixels) {
    static int last_x, last_y, last_w, last_h;
    static uint8_t *previous;
    // A small update elsewhere invalidates the reference as well. Bound
    // backing memory and skip caching full-screen images above four MP.
    int size = 4*w*h;
    if (size < 256*1024 || size > 16*1024*1024 || h < 128) {
        last_w=0;
        return 0;
    }
    int top, bottom, dy=0;
    if (x==last_x && y==last_y && w==last_w && h==last_h) {
        dy = find_scroll(previous,pixels,w,h,&top,&bottom);
    } else {
        uint8_t *buffer = realloc(previous,size);
        if (!buffer) { last_w=0; return 0; }
        previous=buffer;
        last_x=x; last_y=y; last_w=w; last_h=h;
    }
    memcpy(previous,pixels,size);
    if (!dy) return 0;
    // Both edge bands are in scan order, with one count and RGB per run.
    // Complex edges continue through the existing lossless video encoder.
    static uint8_t data[65536];
    int rows=top+bottom, n=6;
    data[0]=(uint16_t)dy>>8; data[1]=dy;
    data[2]=top>>8; data[3]=top;
    data[4]=rows>>8; data[5]=rows;
    for (int band=0; band<2; ++band) {
        int start=band ? h-bottom : 0, end=band ? h : top;
        for (int i=start*w; i<end*w;) {
            if (n+5 > (int)sizeof(data)) return 0;
            int count=1;
            const uint8_t *bgr=pixels+4*i;
            while (count<65535 && i+count<end*w && !memcmp(bgr,bgr+4*count,3)) ++count;
            data[n++]=count>>8; data[n++]=count;
            data[n++]=bgr[2]; data[n++]=bgr[1]; data[n++]=bgr[0];
            i+=count;
        }
    }
    record(SCROLL,x,y,w,h,data,n);
    return 1;
}

static void paint(int x,int y,int w,int h) {
    REQUIRE(x>=0 && y>=0 && w>0 && h>0 && x+w<=width && y+h<=height);
    int raw=w*h<=MAX_TILE;
    if (!raw) {
        // Some decoders reject very narrow coded dimensions.
        if (w<64) w=64;
        if (h<64) h=64;
        if (x+w>width) x=width-w;
        if (y+h>height) y=height-h;
        if (!encoder || w!=encoder->width || h!=encoder->height) configure(w,h);
    }
    REQUIRE(av_frame_is_writable(frame));
    image->width=w; image->height=h; image->bytes_per_line=4*w;
    REQUIRE(XShmGetImage(display,root,image,x,y,AllPlanes));
    uint8_t *pixels=(uint8_t*)image->data;
    if (scroll_enabled && scroll(x,y,w,h,pixels)) return;
    if (raw) {
        rgba(pixels,w*h);
        record(TILE,x,y,w,h,pixels,4*w*h);
        return;
    }
    frame->width=w; frame->height=h; frame->linesize[0]=4*w;
    frame->pts=pts++;
    REQUIRE(avcodec_send_frame(encoder,frame)==0);
    REQUIRE(avcodec_receive_packet(encoder,packet)==0);
    record(packet->flags&AV_PKT_FLAG_KEY ? KEY_FRAME : DELTA,
           x,y,w,h,packet->data,packet->size);
    av_packet_unref(packet);
}

static void run(int damage_event,int cursor_event) {
    Damage damage=XDamageCreate(display,root,XDamageReportNonEmpty);
    XserverRegion parts=XFixesCreateRegion(display,NULL,0);
    XFixesSelectCursorInput(display,root,XFixesDisplayCursorNotifyMask);
    XDamageSubtract(display,damage,None,None);
    record(GEOMETRY,0,0,width,height,NULL,0);
    paint(0,0,width,height);
    pointer_shape();
    pointer_position();
    int64_t check_at = now_ms() + 125;
    int pending=1,dirty=0;
    unsigned char commands[16*128];
    size_t used=0;
    while (!stopped) {
        int shape=0;
        while (XPending(display)) {
            XEvent event;
            XNextEvent(display,&event);
            if (event.type==damage_event) dirty=1;
            if (event.type==cursor_event) shape=1;
        }
        if (shape) pointer_shape();
        // A single outstanding paint bounds memory. XDamage merges updates
        // until the receiver acknowledges the previous drawing operation.
        if (!pending && dirty) {
            dirty=0;
            XDamageSubtract(display,damage,None,parts);
            int n=0;
            XRectangle box={0};
            XRectangle *rects=XFixesFetchRegionAndBounds(display,parts,&n,&box);
            if (rects) XFree(rects);
            if (n>0) {
                paint(box.x,box.y,box.width,box.height);
                pending=1;
            }
        }
        int64_t now = now_ms();
        if (now >= check_at) {
            pointer_position();
            check_at = now + 125;
        }
        if (XPending(display)) continue;
        struct pollfd fds[]={{0,POLLIN,0},{ConnectionNumber(display),POLLIN,0}};
        int ready=poll(fds,2,(int)(check_at - now));
        if (ready<0 && errno==EINTR) continue;
        if (ready<0 || (fds[1].revents & ~POLLIN)) break;
        if (!fds[0].revents) continue;
        ssize_t bytes=read(0,commands+used,sizeof(commands)-used);
        if (bytes<=0) break;
        used+=bytes;
        size_t i=0;
        int motion=0;
        for (;i+16<=used;i+=16) {
            const unsigned char *p=commands+i;
            if (*p==ACK) {
                REQUIRE(pending && !memcmp(p+1,(unsigned char[15]){0},15));
                pending=0;
            } else {
                REQUIRE(input_apply(p));
                if (*p==2) motion=1;
            }
        }
        used-=i;
        memmove(commands,commands+i,used);
        XFlush(display);
        if (motion) pointer_position();
    }
}
int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--revision")) {
        puts("display-@SOURCE_REVISION@");
        return 0;
    }
    if (argc == 2 && !strcmp(argv[1], "--check")) {
        av_log_set_level(AV_LOG_ERROR);
        configure(64, 64);
        avcodec_free_context(&encoder);
        return 0;
    }
    if (argc != 1) return 2;
    signal(SIGPIPE,SIG_IGN);
    struct sigaction action={.sa_handler=stop};
    sigaction(SIGHUP,&action,NULL);
    sigaction(SIGTERM,&action,NULL);
    av_log_set_level(AV_LOG_ERROR);
    const char *capability=getenv("CREANCE_DISPLAY_SCROLL");
    scroll_enabled=capability && !strcmp(capability,"1");
    display=XOpenDisplay(":99");
    REQUIRE(display);
    int s=DefaultScreen(display),de,ce,err;
    width=DisplayWidth(display,s); height=DisplayHeight(display,s);
    root=DefaultRootWindow(display);
    REQUIRE(width>=64 && width<=4096 && height>=64 && height<=2304);
    REQUIRE(DefaultDepth(display,s)==24 && XShmQueryExtension(display));
    REQUIRE(XDamageQueryExtension(display,&de,&err) && XFixesQueryExtension(display,&ce,&err));
    REQUIRE(input_init(display));
    REQUIRE(!atexit(input_release));
    XShmSegmentInfo shm={0};
    image=XShmCreateImage(display,DefaultVisual(display,s),24,ZPixmap,NULL,&shm,width,height);
    REQUIRE(image && image->bits_per_pixel==32 && image->red_mask==0xff0000 && image->byte_order==LSBFirst);
    int bytes=4*width*height;
    shm.shmid=shmget(IPC_PRIVATE,bytes,IPC_CREAT|0600);
    REQUIRE(shm.shmid>=0);
    shm.shmaddr=image->data=shmat(shm.shmid,NULL,0);
    REQUIRE(shmctl(shm.shmid,IPC_RMID,NULL)==0 && shm.shmaddr!=(char*)-1);
    REQUIRE(XShmAttach(display,&shm));
    frame=av_frame_alloc(); packet=av_packet_alloc();
    REQUIRE(frame && packet);
    frame->format=AV_PIX_FMT_BGR0;
    frame->colorspace=AVCOL_SPC_RGB;
    frame->color_range=AVCOL_RANGE_JPEG;
    frame->data[0]=(uint8_t*)image->data;
    frame->buf[0]=av_buffer_create(frame->data[0],bytes,keep_segment,NULL,0);
    REQUIRE(frame->buf[0]);
    run(de+XDamageNotify,ce+XFixesCursorNotify);
    // Process exit detaches the IPC_RMID segment and frees all X resources.
    return 0;
}
