#!/usr/bin/env python3
"""Run GPU-required COSMIC application probes at several sandbox counts.

Measures rendering correctness and application draw callbacks, not client FPS.
Requires a configured NVIDIA Container Toolkit and the assigned DRM device.
"""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import re
import subprocess
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--image', required=True)
parser.add_argument('--output', type=Path, default=Path('/var/lib/subtract-gpu-suite'))
parser.add_argument('--counts', default='1,2,4,8')
parser.add_argument('--dry-run', action='store_true')
args = parser.parse_args()
counts = [int(n) for n in args.counts.split(',')]
if not counts or any(n not in (1, 2, 4, 8) for n in counts):
    parser.error('--counts must contain 1,2,4 or 8')


def command(name):
    return ['docker', 'run', '-d', '--name', name, '--shm-size=1g',
            '--memory=2500m', '--pids-limit=512', '--gpus', 'all', '--runtime', 'nvidia',
            '--device=/dev/dri/renderD128', '-e', 'SUBTRACT_RENDERER=gpu',
            args.image]


if args.dry_run:
    print(json.dumps({'counts': counts, 'example_command': command('subtract-gpu-suite-1')}))
    raise SystemExit(0)
if not Path('/dev/dri/renderD128').is_char_device():
    raise SystemExit('GPU suite requires /dev/dri/renderD128; no software fallback.')
args.output.mkdir(parents=True, exist_ok=True, mode=0o700)
args.output.chmod(0o700)
results = {'measurement': 'GPU-required full COSMIC sessions; application draw callbacks, not delivered frames',
           'image': args.image, 'counts': {}, 'started': time.time()}
names = []
per_session_memory = None
deadline = time.monotonic() + 900


def run(argv, **kwargs):
    return subprocess.run(argv, text=True, capture_output=True, timeout=kwargs.pop('timeout', 60), **kwargs)


def save():
    path = args.output / 'results.json'
    path.write_text(json.dumps(results, indent=2))
    path.chmod(0o600)


probe = '''import os,subprocess
from pathlib import Path
pid=subprocess.check_output(['pgrep','-u','1000','-x','cosmic-panel'],text=True).split()[0]
env=dict(x.split('=',1) for x in (Path('/proc')/pid/'environ').read_bytes().decode().split('\\0') if '=' in x)
env['GDK_BACKEND']='wayland'
raise SystemExit(subprocess.run(['python3','/opt/subtract/benchmark_remote_render.py','--seconds','10','--require-gpu'],env=env).returncode)
'''


def benchmark(name):
    p = run(['docker', 'exec', '-u', 'ubuntu', name, 'python3', '-c', probe], timeout=45)
    lines = []
    for line in p.stdout.splitlines():
        try:
            lines.append(json.loads(line))
        except json.JSONDecodeError:
            pass
    return {'returncode': p.returncode, 'measurements': lines, 'stderr': p.stderr[-3000:]}


try:
    for count in counts:
        if time.monotonic() > deadline:
            results['counts'][str(count)] = {'skipped': 'suite deadline'}
            continue
        available = int(re.search(r'MemAvailable:\s+(\d+)', Path('/proc/meminfo').read_text())[1]) * 1024
        if per_session_memory and per_session_memory * count * 1.3 + 2 * 1024**3 > available:
            results['counts'][str(count)] = {'skipped': 'insufficient CPU RAM based on measured first session'}
            continue
        record = results['counts'][str(count)] = {}
        for index in range(count):
            name = f'subtract-gpu-suite-{index + 1}'
            p = run(command(name), timeout=90)
            if p.returncode:
                raise RuntimeError(p.stderr)
            names.append(name)
        ready_deadline = time.monotonic() + 90
        while time.monotonic() < ready_deadline:
            if all(run(['docker', 'exec', name, 'pgrep', '-x', 'cosmic-panel']).returncode == 0 for name in names):
                break
            time.sleep(2)
        else:
            raise RuntimeError('COSMIC did not become ready')
        time.sleep(5)
        with concurrent.futures.ThreadPoolExecutor(max_workers=count) as pool:
            record['sessions'] = list(pool.map(benchmark, names))
        record['gpu'] = run(['nvidia-smi', '--query-gpu=name,memory.used,utilization.gpu', '--format=csv']).stdout
        record['memory'] = run(['docker', 'stats', '--no-stream', '--format', '{{.Name}} {{.MemUsage}}', *names]).stdout
        if count == 1:
            match = re.search(r'([\d.]+)(GiB|MiB)', record['memory'])
            if match:
                per_session_memory = float(match[1]) * (1024**3 if match[2] == 'GiB' else 1024**2)
        record['correctness_passed'] = all(
            item['returncode'] == 0
            and any(line.get('physical_size') == [3024, 1986] for line in item['measurements'])
            for item in record['sessions'])
        for name in names:
            p = run(['docker', 'logs', '--tail', '120', name])
            (args.output / f'{count}-{name}.log').write_text(p.stdout + p.stderr)
        run(['docker', 'rm', '-f', *names], timeout=90)
        names.clear()
        save()
        print(json.dumps({'count': count, 'correctness_passed': record['correctness_passed']}), flush=True)
except Exception as error:
    results['error'] = str(error)
    raise
finally:
    if names:
        run(['docker', 'rm', '-f', *names], timeout=90)
    results['finished'] = time.time()
    save()
