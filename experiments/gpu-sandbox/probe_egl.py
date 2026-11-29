#!/usr/bin/env python3
"""Offscreen EGL throughput probe. This does not measure desktop/client FPS."""
import argparse
import ctypes as C
import ctypes.util
import json
import time

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--seconds', type=float, default=5)
p.add_argument('--readback', action='store_true')
a = p.parse_args()
egl = C.CDLL(ctypes.util.find_library('EGL') or 'libEGL.so.1')
egl.eglGetProcAddress.argtypes = [C.c_char_p]
egl.eglGetProcAddress.restype = C.c_void_p


def api(name, result, *arguments):
    address = egl.eglGetProcAddress(name.encode())
    if not address:
        raise RuntimeError('Unavailable EGL function: ' + name)
    return C.CFUNCTYPE(result, *arguments)(address)


query = api('eglQueryDevicesEXT', C.c_uint, C.c_int, C.POINTER(C.c_void_p), C.POINTER(C.c_int))
display_for = api('eglGetPlatformDisplayEXT', C.c_void_p, C.c_uint, C.c_void_p, C.POINTER(C.c_int))
initialize = api('eglInitialize', C.c_uint, C.c_void_p, C.POINTER(C.c_int), C.POINTER(C.c_int))
choose = api('eglChooseConfig', C.c_uint, C.c_void_p, C.POINTER(C.c_int), C.POINTER(C.c_void_p), C.c_int, C.POINTER(C.c_int))
bind = api('eglBindAPI', C.c_uint, C.c_uint)
surface_for = api('eglCreatePbufferSurface', C.c_void_p, C.c_void_p, C.c_void_p, C.POINTER(C.c_int))
context_for = api('eglCreateContext', C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p, C.POINTER(C.c_int))
current = api('eglMakeCurrent', C.c_uint, C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p)
devices = (C.c_void_p * 16)()
count = C.c_int()
if not query(16, devices, C.byref(count)):
    raise SystemExit('EGL device enumeration failed')
gl = C.CDLL(ctypes.util.find_library('GLESv2') or 'libGLESv2.so.2')
gl.glGetString.argtypes = [C.c_uint]
gl.glGetString.restype = C.c_char_p
gl.glClearColor.argtypes = [C.c_float] * 4
gl.glClear.argtypes = [C.c_uint]
gl.glFinish.argtypes = []
gl.glReadPixels.argtypes = [C.c_int, C.c_int, C.c_int, C.c_int, C.c_uint, C.c_uint, C.c_void_p]
gl.glCreateShader.argtypes = [C.c_uint]
gl.glCreateShader.restype = C.c_uint
gl.glShaderSource.argtypes = [C.c_uint, C.c_int, C.POINTER(C.c_char_p), C.POINTER(C.c_int)]
gl.glCompileShader.argtypes = [C.c_uint]
gl.glGetShaderiv.argtypes = [C.c_uint, C.c_uint, C.POINTER(C.c_int)]
gl.glCreateProgram.restype = C.c_uint
gl.glAttachShader.argtypes = [C.c_uint, C.c_uint]
gl.glLinkProgram.argtypes = [C.c_uint]
gl.glUseProgram.argtypes = [C.c_uint]
gl.glGetAttribLocation.argtypes = [C.c_uint, C.c_char_p]
gl.glGetUniformLocation.argtypes = [C.c_uint, C.c_char_p]
gl.glUniform1f.argtypes = [C.c_int, C.c_float]
gl.glGenBuffers.argtypes = [C.c_int, C.POINTER(C.c_uint)]
gl.glBindBuffer.argtypes = [C.c_uint, C.c_uint]
gl.glBufferData.argtypes = [C.c_uint, C.c_ssize_t, C.c_void_p, C.c_uint]
gl.glEnableVertexAttribArray.argtypes = [C.c_uint]
gl.glVertexAttribPointer.argtypes = [C.c_uint, C.c_int, C.c_uint, C.c_uint, C.c_int, C.c_void_p]
gl.glDrawArrays.argtypes = [C.c_uint, C.c_int, C.c_int]
gl.glViewport.argtypes = [C.c_int] * 4
gl.glGetError.restype = C.c_uint
width, height = 3024, 1986
attempts = []
for device in devices[:count.value]:
    display = display_for(0x313F, device, None)
    major, minor = C.c_int(), C.c_int()
    if not display or not initialize(display, C.byref(major), C.byref(minor)):
        continue
    bind(0x30A0)
    attributes = (C.c_int * 13)(0x3033, 1, 0x3040, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3038)
    config, configs = C.c_void_p(), C.c_int()
    if not choose(display, attributes, C.byref(config), 1, C.byref(configs)) or not configs.value:
        continue
    surface = surface_for(display, config, (C.c_int * 5)(0x3057, width, 0x3056, height, 0x3038))
    context = context_for(display, config, None, (C.c_int * 3)(0x3098, 2, 0x3038))
    if not surface or not context or not current(display, surface, surface, context):
        continue
    renderer = (gl.glGetString(0x1F01) or b'unknown').decode(errors='replace')
    attempts.append(renderer)
    if renderer == 'unknown' or any(x in renderer.lower() for x in ('llvmpipe', 'softpipe', 'software', 'swrast')):
        continue
    program = gl.glCreateProgram()
    for kind, source in [(0x8B31, b'attribute vec2 position; void main(){gl_Position=vec4(position,0.0,1.0);}'),
                         (0x8B30, b'precision highp float; uniform float phase; void main(){vec2 p=gl_FragCoord.xy*.008; vec3 c=.5+.5*sin(vec3(p.x,p.y,p.x+p.y)+phase); gl_FragColor=vec4(c,1.0);}')]:
        shader = gl.glCreateShader(kind)
        code = C.c_char_p(source)
        gl.glShaderSource(shader, 1, C.byref(code), None)
        gl.glCompileShader(shader)
        status = C.c_int()
        gl.glGetShaderiv(shader, 0x8B81, C.byref(status))
        if not status.value:
            raise RuntimeError('Shader compilation failed')
        gl.glAttachShader(program, shader)
    gl.glLinkProgram(program)
    gl.glUseProgram(program)
    vertices = (C.c_float * 8)(-1, -1, 1, -1, -1, 1, 1, 1)
    buffer = C.c_uint()
    gl.glGenBuffers(1, C.byref(buffer))
    gl.glBindBuffer(0x8892, buffer.value)
    gl.glBufferData(0x8892, C.sizeof(vertices), vertices, 0x88E4)
    position = gl.glGetAttribLocation(program, b'position')
    phase = gl.glGetUniformLocation(program, b'phase')
    gl.glEnableVertexAttribArray(position)
    gl.glVertexAttribPointer(position, 2, 0x1406, 0, 0, None)
    gl.glViewport(0, 0, width, height)
    pixels = C.create_string_buffer(width * height * 4) if a.readback else None
    started = time.monotonic()
    frames = 0
    while time.monotonic() - started < a.seconds:
        gl.glClearColor((frames % 256) / 255, .3, .6, 1)
        gl.glClear(0x00004000)
        gl.glUniform1f(phase, (frames % 1024) * .01)
        gl.glDrawArrays(0x0005, 0, 4)
        if pixels is not None:
            gl.glReadPixels(0, 0, width, height, 0x1908, 0x1401, pixels)
        gl.glFinish()
        frames += 1
    error = gl.glGetError()
    if error:
        raise RuntimeError('GL error: ' + hex(error))
    elapsed = time.monotonic() - started
    print(json.dumps({'renderer': renderer, 'physical_size': [width, height],
                      'readback': a.readback, 'frames': frames, 'seconds': round(elapsed, 3),
                      'throughput_fps': round(frames / elapsed, 2),
                      'measurement': 'offscreen full-frame shader throughput; excludes desktop composition, capture, codec and client'}), flush=True)
    raise SystemExit(0)
print(json.dumps({'error': 'No hardware EGL context', 'devices': count.value, 'renderers': attempts}), flush=True)
raise SystemExit(1)
