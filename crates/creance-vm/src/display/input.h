#ifndef CREANCE_INPUT_H
#define CREANCE_INPUT_H
#include <X11/Xlib.h>
/* One non-threaded transport per process. Return 0 on invalid or unsupported input. */
int input_init(Display *d);
int input_apply(const unsigned char packet[16]);
void input_release(void);
#endif
