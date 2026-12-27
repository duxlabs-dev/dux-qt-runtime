"""Runs every collected plugin in the shell, on Qt and on ours, each batch in a container of its own. See README.md."""
import argparse, concurrent.futures as cf, json, os, re, shutil, subprocess as sp, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = Path(os.environ.get('DUX_ROOT', Path.home() / 'dux-rune'))
ORACLE = ROOT / 'ref/plugins-oracle'
# Gives the session a keyboard: `inject layout us , sleep 60`.
INJECT = Path(os.environ.get('APP_TOOLS', ROOT / 'agents/files-run/apps')) / 'in/release/inject'
SWAY = Path(os.environ.get('SWAY_PREFIX', '/tmp/qr/wl/usr'))
IMAGE = 'dux-plugin-box:3'
# The walks' pointer and keyboard: cargo build --release in tests/walks/driver.
DRIVER = Path(os.environ.get('WALKDRIVE', HERE.parent / 'walks/driver/target/release/walkdrive'))
SOURCES = {'.qml', '.js', '.mjs', '.json'}


def image():
    """No system of its own: only folders to put the machine's files on."""
    if sp.run(['docker', 'image', 'inspect', IMAGE], capture_output=True).returncode == 0:
        return
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        for d in ('usr', 'etc/fonts', 'etc/alternatives', 'etc/glvnd', 'etc/vulkan', 'tmp', 'proc', 'dev', 'sys', 'var', 'run', 'opt',
                  'drv/bin', 'box', 'plugins', 'out', 'calls', 'sway', 'stub', 'qt', str(ORACLE)[1:] + '/qt6', str(ORACLE)[1:] + '/build'):
            (t / d).mkdir(parents=True, exist_ok=True)
        for f in ('etc/passwd', 'etc/group', 'etc/ld.so.cache', 'opt/rune', 'inject', 'walkdrive'):
            (t / f).touch()
        for d in ('bin', 'lib', 'sbin'):
            (t / d).symlink_to('usr/' + d)
        tar = sp.Popen(['tar', '-C', t, '-c', '.'], stdout=sp.PIPE)
        sp.run(['docker', 'import', '-', IMAGE], stdin=tar.stdout, check=True, capture_output=True)


def text(folder):
    return '\n'.join(f.read_text(errors='replace') for f in sorted(folder.rglob('*'))
                     if f.suffix in SOURCES and f.is_file() and not f.is_symlink() and f.stat().st_size < 2e6)


def take(source, to):
    """Copies a plugin without what could run: libraries, links that lead out, and the right to execute."""
    for at, dirs, files in os.walk(source):
        dirs[:] = [d for d in dirs if d not in ('.git', 'node_modules', 'target') and not (Path(at) / d).is_symlink()]
        there = to / Path(at).relative_to(source)
        there.mkdir(parents=True, exist_ok=True)
        for f in files:
            f = Path(at) / f
            if f.is_symlink():
                if f.resolve().is_relative_to(source.resolve()) and f.is_file():
                    shutil.copyfile(f, there / f.name)
            elif re.search(r'\.so(\.|$)', f.name) or f.stat().st_size > 3e7 or not f.is_file():
                continue
            else:
                shutil.copyfile(f, there / f.name)


def prepare(data, work, look):
    entries = [e for e in json.loads((data / 'index.json').read_text()) if not e['fault']]
    plugins, names = [], set(os.listdir('/usr/bin'))
    for e in entries:
        to = work / 'plugins' / e['entry']
        if not to.exists():
            take(data / e['dir'], to)
        manifest = json.loads((to / 'plugin.json').read_text(encoding='utf-8-sig'))
        registry = json.loads((data / f"dux-plugin-registry/plugins/{e['entry']}.json").read_text())
        source = text(to)
        for m in re.finditer(r'''\[\s*["']([A-Za-z][\w.+-]{1,40})["']''', source):
            names.add(m[1])
        for word in registry.get('dependencies') or []:
            names.update(re.findall(r'[A-Za-z][\w.+-]{1,40}', str(word)))
        plugins.append(dict(entry=e['entry'], id=manifest['id'], settings=bool(manifest.get('settings')),
                            controls=bool(re.search(r'\b(ccWidget\w+|controlCenterWidget|ccDetailContent|ccExpandedContent)\s*:', source))))
    (work / 'plugins.json').write_text(json.dumps(plugins, indent=1))
    stubs = work / 'stubs'
    if not stubs.exists():
        stubs.mkdir()
        for n in names:
            (stubs / n).symlink_to('/stub/stub')
    for name, kind in (('stub', 'bin'), ('clock', 'cdylib')):
        source, made = HERE / f'{name}.rs', work / 'stub' / name
        if not made.exists() or made.stat().st_mtime < source.stat().st_mtime:
            made.parent.mkdir(exist_ok=True)
            sp.run([Path.home() / '.cargo/bin/rustc', '--edition', '2024', '-O', '--crate-type', kind, '-o', made, source], check=True)
    box = work / 'box'
    if not box.exists():
        source = ROOT / 'ref/dux-shell/quickshell'
        shutil.copytree(source, box / 'config', ignore=lambda d, n: ['DCommon'] if Path(d) == source else [], symlinks=False, ignore_dangling_symlinks=True)
        shutil.copytree(ROOT / 'ref/dux-qml-common/DCommon', box / 'config/DCommon')
        shutil.copytree(ROOT / 'ref/dux-shell/assets', box / 'assets', dirs_exist_ok=True) if (ROOT / 'ref/dux-shell/assets').is_dir() else None
        main = box / 'config/shell.qml'
        body = main.read_text().rstrip()
        assert body.endswith('}')
        main.write_text(body[:-1] + '\n    Probe {}\n}\n')
        (box / 'passwd').write_text(f'alex:x:{os.getuid()}:{os.getgid()}:Alex Doe:/tmp/Alex:/bin/sh\n')
        (box / 'group').write_text(f'alex:x:{os.getgid()}:\n')
    if look == 'use':
        # The walks' probe in each window tells what it shows.
        box = work / 'box-use'
        if not box.exists():
            shutil.copytree(work / 'box', box)
            sp.run([sys.executable, HERE.parent / 'walks/inject.py', box / 'config'], check=True, stdout=sp.DEVNULL)
            # A window that has one is that small for a moment on Qt, and labels with a binding loop stay cut from then on.
            for f in (box / 'config').rglob('*.qml'):
                source = f.read_text()
                if re.search(r'^\s+minimumSize: ', source, re.M):
                    f.write_text(re.sub(r'^\s+minimumSize: .*\n', '', source, flags=re.M))
    shutil.copy(HERE / 'Probe.qml', box / 'config/Probe.qml')
    for f in (HERE / 'inside.py', HERE / 'use.py', HERE.parent / 'apps/bus.conf'):
        shutil.copy(f, box / f.name)
    return plugins


def batch(work, engine, ours, number, plugins, limit, only='', turn=1, cpus='4'):
    results = work / (engine + (only and '-' + only) + (str(turn) if turn > 1 else ''))
    box = work / ('box-use' if only == 'use' else 'box')
    out = results / f'batch{number}'
    number = str(number)
    shutil.rmtree(out, ignore_errors=True)
    (out / 'calls').mkdir(parents=True)
    (out / 'batch.json').write_text(json.dumps(plugins))
    name = f'dux-plugins-{os.getpid()}-{results.name}-{number}'
    ro = {'/usr': '/usr', work / 'stubs': '/usr/bin', '/usr/bin': '/drv/bin', work / 'stub': '/stub', '/etc/fonts': '/etc/fonts',
          '/etc/alternatives': '/etc/alternatives', '/etc/glvnd': '/etc/glvnd', '/etc/vulkan': '/etc/vulkan', '/etc/ld.so.cache': '/etc/ld.so.cache',
          box / 'passwd': '/etc/passwd', box / 'group': '/etc/group', box: '/box', work / 'plugins': '/plugins',
          SWAY: '/sway', ours: '/opt/rune', INJECT: '/inject',
          ORACLE / 'qt6': ORACLE / 'qt6', ORACLE / 'build': ORACLE / 'build'}
    if engine == 'qt':
        # It may not be there.
        del ro[ours]
    if only == 'use':
        ro[DRIVER] = '/walkdrive'
        if engine != 'qt' or turn > 1:
            # What the first run of Qt did is what all others do.
            ro[work / 'qt-use'] = '/qt'
    cmd = ['docker', 'run', '--rm', '--name', name, '--network', 'none', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
           '--read-only', '--pids-limit', '3000', '--memory', '6g', '--cpus', cpus, '--cpu-shares', '256', '--user', f'{os.getuid()}:{os.getgid()}',
           '--tmpfs', '/tmp:exec,mode=1777', '--tmpfs', '/usr/local', '--hostname', 'box', '-e', 'PATH=/drv/bin', '-e', 'PASS=' + only, '-e', f'ORACLE={ORACLE}', '-e', f"REST={os.environ.get('REST', '.7')}"]
    for a, b in ro.items():
        cmd += ['-v', f'{a}:{b}:ro']
    cmd += ['-v', f'{out}:/out', '-v', f'{out}/calls:/calls', IMAGE, '/drv/bin/dbus-run-session', '--config-file=/box/bus.conf', '--',
            '/drv/bin/python3', '-I', '/box/inside.py', engine]
    begun = time.monotonic()
    try:
        r = sp.run(cmd, stdin=sp.DEVNULL, capture_output=True, text=True, timeout=limit)
        fault = r.stderr[-600:] if r.returncode else ''
    except sp.TimeoutExpired:
        sp.run(['docker', 'kill', name], capture_output=True)
        fault = 'timed out'
    if fault:
        (out / 'fault').write_text(fault)
    for p in plugins:
        there = results / p['id']
        shutil.rmtree(there, ignore_errors=True)
        if (out / p['id']).exists():
            (out / p['id']).rename(there)
    return f'{results.name} {number}: {len(plugins)} plugins in {time.monotonic() - begun:.0f} s {fault[-200:]}'


def main():
    p = argparse.ArgumentParser()
    p.add_argument('data', type=Path)
    p.add_argument('work', type=Path)
    p.add_argument('only', nargs='*', help='ids, or parts of an entry name')
    p.add_argument('--engine', action='append', choices=['qt', 'ours'])
    p.add_argument('--ours', type=Path, default=HERE.parents[1] / 'target/release/dux-qt-runtime')
    p.add_argument('--left', dest='look', action='store_const', const='left', default='', help='look at what plugins leave behind instead')
    p.add_argument('--files', dest='look', action='store_const', const='files', help='load each of their documents instead')
    p.add_argument('--use', dest='look', action='store_const', const='use', help='click, type and change settings instead')
    p.add_argument('--turn', type=int, default=1, help='of --use: 2 and up repeat what the first did, into folders of their own')
    p.add_argument('--cpus', default='4', help='of each container')
    p.add_argument('--batch', type=int, default=10)
    p.add_argument('--jobs', type=int, default=4)
    a = p.parse_intermixed_args()
    a.data, a.work = a.data.resolve(), a.work.resolve()
    a.work.mkdir(parents=True, exist_ok=True)
    for e in a.engine or ['qt', 'ours']:
        (a.work / f"{e}{a.look and '-' + a.look}.pid").write_text(f'{os.getpid()}\n')
    image()
    plugins = prepare(a.data, a.work, a.look)
    if a.only:
        plugins = [q for q in plugins if q['id'] in a.only or any(o in q['entry'] for o in a.only)]
    ours = a.work / ('rune' + (str(a.turn) if a.turn > 1 else ''))
    if 'ours' in (a.engine or ['ours']) and a.ours.resolve() != ours:
        # Another run may be using the last one.
        shutil.copy(a.ours, ours.with_suffix('.new'))
        ours.with_suffix('.new').replace(ours)
    engines = a.engine or ['qt', 'ours']
    parts = [plugins[i:i + a.batch] for i in range(0, len(plugins), a.batch)]
    # A few run again keep their own logs: what the others wrote stays.
    names = ['-' + part[0]['id'] if a.only else i for i, part in enumerate(parts)]
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        limit = 180 if a.look == 'use' else 60
        run = lambda i, part, those: [print(batch(a.work, e, ours, i, part, 90 + limit * len(part), a.look, a.turn, a.cpus), flush=True) for e in those]
        # Ours repeats what Qt did, so it has to wait for it.
        jobs = [pool.submit(run, i, part, those) for i, part in zip(names, parts) for those in ([engines] if a.look == 'use' else [[e] for e in engines])]
        for j in cf.as_completed(jobs):
            j.result()


main()
