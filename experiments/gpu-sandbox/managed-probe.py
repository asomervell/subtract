#!/usr/bin/env python3
"""Bounded managed-GPU capability test; retain failures as explicit results."""
from pathlib import Path
import json
import os
import subprocess
import time
import concurrent.futures
import grp
import stat

output = Path('/opt/ml/model')
output.mkdir(parents=True, exist_ok=True)
results = {'started': time.time(), 'devices': sorted(str(p) for p in Path('/dev').glob('nvidia*')),
           'drm_devices': sorted(str(p) for p in Path('/dev/dri').glob('*'))}
results['sysfs_drm'] = {str(p): p.read_text().strip() for p in Path('/sys/class/drm').glob('renderD*/dev')}


def run(name, command, seconds=90):
    try:
        p = subprocess.run(command, text=True, capture_output=True, timeout=seconds)
        result = {'returncode': p.returncode, 'stdout': p.stdout[-12000:], 'stderr': p.stderr[-5000:]}
    except (OSError, subprocess.TimeoutExpired) as error:
        result = {'error': str(error)}
    results[name] = result
    print(json.dumps({name: result}), flush=True)
    (output / 'results.json').write_text(json.dumps(results, indent=2))
    return result


print(json.dumps({'gpu_devices': results['devices'], 'drm_devices': results['drm_devices']}), flush=True)
run('nvidia', ['nvidia-smi', '--query-gpu=name,driver_version,memory.total', '--format=csv'])
# Some runtimes expose an assigned GPU's sysfs entry without its DRM device
# node. Create only nodes whose PCI address matches the GPU assigned to this
# container, and retain them only if the runtime already permits opening them.
# An absent node/module or a device-cgroup denial remains a failed capability.
assigned = subprocess.run(['nvidia-smi', '--query-gpu=pci.bus_id', '--format=csv,noheader'],
                          capture_output=True, text=True)
buses = {line.strip().lower()[-12:] for line in assigned.stdout.splitlines()}
results['render_node_setup'] = []
for path in Path('/sys/class/drm').glob('renderD*/dev'):
    pci = (path.parent / 'device').resolve().name.lower()
    if pci not in buses:
        continue
    node = Path('/dev/dri') / path.parent.name
    created = False
    try:
        if not node.exists():
            node.parent.mkdir(exist_ok=True)
            major, minor = map(int, path.read_text().strip().split(':'))
            os.mknod(node, stat.S_IFCHR | 0o660, os.makedev(major, minor))
            os.chown(node, 0, grp.getgrnam('render').gr_gid)
            created = True
        fd = os.open(node, os.O_RDWR)
        os.close(fd)
        results['render_node_setup'].append({'node': str(node), 'accessible': True})
    except (OSError, KeyError) as error:
        results['render_node_setup'].append({'node': str(node), 'error': str(error)})
        if created:
            node.unlink(missing_ok=True)
results['drm_devices'] = sorted(str(p) for p in Path('/dev/dri').glob('renderD*'))
run('egl', ['python3', '/opt/subtract/probe_egl.py'])
run('egl_readback', ['python3', '/opt/subtract/probe_egl.py', '--readback'])
if results['egl'].get('returncode') == 0:
    # Separate EGL processes share the assigned GPU. These are not full desktop
    # sandboxes, so the result measures graphics contention, not desktop density.
    for count in (2, 4, 8):
        with concurrent.futures.ThreadPoolExecutor(max_workers=count) as pool:
            workers = list(pool.map(lambda _: subprocess.run(
                ['python3', '/opt/subtract/probe_egl.py', '--seconds', '5'],
                capture_output=True, text=True, timeout=30), range(count)))
        results['shared_egl_' + str(count)] = [
            {'returncode': p.returncode, 'stdout': p.stdout[-2000:], 'stderr': p.stderr[-2000:]}
            for p in workers]
        print(json.dumps({'shared_egl_' + str(count): results['shared_egl_' + str(count)]}), flush=True)
run('nvenc', ['ffmpeg', '-hide_banner', '-benchmark', '-f', 'lavfi', '-i',
              'color=c=blue:s=3024x1986:r=240', '-frames:v', '480', '-vf',
              'format=nv12,hwupload_cuda', '-c:v', 'h264_nvenc', '-preset', 'p1',
              '-tune', 'ull', '-b:v', '60M', '-f', 'null', '-'])
# Only try a GPU-required desktop when a graphics render node is actually exposed.
if results['drm_devices']:
    log = (output / 'desktop.log').open('w')
    process = subprocess.Popen(['/bin/bash', '/opt/subtract/entrypoint.sh'],
                               env={**os.environ, 'SUBTRACT_RENDERER': 'gpu'}, stdout=log, stderr=log)
    try:
        time.sleep(20)
        run('desktop_processes', ['ps', '-eo', 'pid,comm'])
        results['desktop_running_after_20s'] = process.poll() is None
    finally:
        process.terminate()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
        log.close()
else:
    results['desktop_running_after_20s'] = False
    results['desktop_blocker'] = 'Managed container does not expose a DRM render node'
results['finished'] = time.time()
(output / 'results.json').write_text(json.dumps(results, indent=2))
print(json.dumps({'diagnostic_complete': True, 'desktop_running': results['desktop_running_after_20s']}), flush=True)
