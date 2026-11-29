#!/usr/bin/env python3
"""Measure native Wayland GL drawing, not delivered client frame rate."""
import argparse
import ctypes
import ctypes.util
import json
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--seconds', type=int, default=20)
parser.add_argument('--require-gpu', action='store_true')
parser.add_argument('--window-stress', action='store_true',
                    help='Repeatedly maximize/restore a native window to expose redraw failures')
args = parser.parse_args()
if not 5 <= args.seconds <= 300:
    parser.error('--seconds must be between 5 and 300')

import gi
gi.require_version('Gtk', '3.0')
from gi.repository import GLib, Gtk

gl = ctypes.CDLL(ctypes.util.find_library('GLESv2') or 'libGLESv2.so.2')
gl.glGetString.argtypes = [ctypes.c_uint]
gl.glGetString.restype = ctypes.c_char_p
gl.glClearColor.argtypes = [ctypes.c_float] * 4
gl.glClear.argtypes = [ctypes.c_uint]
gl.glViewport.argtypes = [ctypes.c_int] * 4
gl.glScissor.argtypes = [ctypes.c_int] * 4
gl.glEnable.argtypes = [ctypes.c_uint]
gl.glDisable.argtypes = [ctypes.c_uint]
area = Gtk.GLArea()
area.set_use_es(True)
area.set_required_version(3, 0)
window = Gtk.Window(title='Subtract render benchmark')
window.add(area)
if args.window_stress:
    window.set_default_size(900, 600)
else:
    window.fullscreen()
state = {'frames': 0, 'total': 0, 'reported': False, 'failed': False}
start = last = time.monotonic()


def render(widget, context):
    global last
    if widget.get_error():
        return False
    if not state['reported']:
        name = (gl.glGetString(0x1F01) or b'unknown').decode(errors='replace')
        vendor = (gl.glGetString(0x1F00) or b'unknown').decode(errors='replace')
        print(json.dumps({'renderer': name, 'vendor': vendor}), flush=True)
        state['reported'] = True
        if args.require_gpu and (name == 'unknown' or any(x in name.lower() for x in ('llvmpipe', 'softpipe', 'swrast', 'software'))):
            state['failed'] = True
            GLib.idle_add(Gtk.main_quit)
            return True
    width = widget.get_allocated_width() * widget.get_scale_factor()
    height = widget.get_allocated_height() * widget.get_scale_factor()
    gl.glViewport(0, 0, width, height)
    gl.glDisable(0x0C11)
    gl.glClearColor(.08, .09, .11, 1)
    gl.glClear(0x00004000)
    # A scrolling grid changes many regions without measuring CPU text drawing.
    offset = 0 if args.window_stress else int((time.monotonic() - start) * 480) % 256
    gl.glEnable(0x0C11)
    for x in range(-256, width, 256):
        gl.glScissor(x + offset, 0, 128, height)
        gl.glClearColor(.2, .55, .85, 1)
        gl.glClear(0x00004000)
    gl.glDisable(0x0C11)
    state['frames'] += 1
    state['total'] += 1
    now = time.monotonic()
    if now - last >= 1:
        print(json.dumps({'draw_fps': round(state['frames'] / (now - last), 2),
                          'physical_size': [width, height]}), flush=True)
        state['frames'] = 0
        last = now
    return True


def tick(widget, clock):
    widget.queue_render()
    return True


area.connect('render', render)
area.add_tick_callback(tick)
window.connect('destroy', Gtk.main_quit)
window.show_all()
if args.window_stress:
    resize_state = {'index': 0}

    def resize_tick():
        if resize_state['index'] % 2:
            window.unmaximize()
        else:
            window.maximize()
        resize_state['index'] += 1
        return True

    GLib.timeout_add(600, resize_tick)
GLib.timeout_add_seconds(args.seconds, lambda: (Gtk.main_quit(), False)[1])
Gtk.main()
error = area.get_error()
print(json.dumps({'frames_drawn': state['total'], 'error': str(error) if error else None,
                  'measurement': 'application draw callbacks; excludes capture, encoding, transport and client display'}), flush=True)
raise SystemExit(1 if error or state['failed'] or not state['total'] else 0)
