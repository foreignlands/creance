"""Drive the production input module and compare the bytes a real PTY receives."""
import ctypes
import os
from pathlib import Path
import subprocess
import sys
import time

work = Path(sys.argv[1]).resolve(strict=True)
assert os.environ.get('CREANCE_INPUT_TEST') == 'isolated'
assert os.environ['DISPLAY'].startswith(':') and int(os.environ['DISPLAY'][1:]) >= 881
assert Path(os.environ['XAUTHORITY']).resolve().is_relative_to(work)
assert Path.home() == work
x = ctypes.CDLL('libX11.so.6')
x.XOpenDisplay.restype = ctypes.c_void_p
display = ctypes.c_void_p(x.XOpenDisplay(None))
inputs = ctypes.CDLL(str(work / 'input.so'))
assert display.value and inputs.input_init(display)


def send(*args):
    assert inputs.input_apply(bytes(args).ljust(16, b'\0')) == 1


def key(code):
    send(1, 1, 0, code)
    send(1, 0, 0, code)


reader = """
import os, sys, signal
from pathlib import Path
signal.alarm(6)
home = Path.home()
(home / 'window').write_text(os.environ['WINDOWID'])
(home / 'line').write_bytes(sys.stdin.buffer.readline())
"""
# No interactive shell or user's X resources. The caller deliberately starts
# in the C locale, just like an SSH session without a usable guest locale.
proc = subprocess.Popen(['xterm', '-wf', '-ut', '-u8', '-e', sys.executable,
                         '-IB', '-c', reader])
try:
    deadline = time.monotonic() + 4
    while not (work / 'window').exists():
        assert time.monotonic() < deadline and proc.poll() is None
        time.sleep(.02)
    wid = int((work / 'window').read_text(), 0)
    assert wid > 1
    x.XSetInputFocus(display, ctypes.c_ulong(wid), 1, 0)
    send(1, 1, 0, 42)
    key(30)
    send(3)
    key(44)
    for scalar in map(ord, '你好🚀'):
        send(4, 0, 0, 0, *scalar.to_bytes(4, 'big'))
    key(28)
    assert proc.wait(timeout=5) == 0
    assert (work / 'line').read_bytes() == 'Az你好🚀\n'.encode()
    print('PASS xterm PTY, physical keys, Unicode and Return')
finally:
    inputs.input_release()
    x.XCloseDisplay(display)
    if proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=3)
