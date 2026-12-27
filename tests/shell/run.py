"""Runs the configs here and compares what they print with what Quickshell on Qt printed, in NAME.out.

    run.py [--record REFERENCE] [--runtime BINARY] [NAME…]

A config quits by itself. It has a home and a runtime directory of its own and no bus. One that starts with
`// compositor` gets a sway without outputs that anybody sees, from SWAY_PREFIX; the others open no windows.
REFERENCE is the binary of dux-qt-runtime.
"""
import argparse, contextlib, concurrent.futures as cf, difflib, os, re, subprocess as sp, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SWAY = Path(os.environ.get('SWAY_PREFIX', '/tmp/qr/wl/usr'))
DRIVERS = Path('/usr/share/vulkan/icd.d')
LAVAPIPE = next((p for p in (DRIVERS / f'lvp_icd.{os.uname().machine}.json', DRIVERS / 'lvp_icd.json') if p.exists()), None)


@contextlib.contextmanager
def compositor(home, env):
    (home / 'sway.conf').write_text('output HEADLESS-1 mode 1000x700@60Hz bg #242833 solid_color\nxwayland disable\n')
    own = env | dict(LD_LIBRARY_PATH=next(map(str, SWAY.glob('lib/*-linux-gnu'))), WLR_BACKENDS='headless',
                     WLR_RENDERER='pixman', WLR_HEADLESS_OUTPUTS='1', WLR_LIBINPUT_NO_DEVICES='1')
    sway = sp.Popen([SWAY / 'bin/sway', '--unsupported-gpu', '-c', home / 'sway.conf'], env=own, stdin=sp.DEVNULL,
                    stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        until = time.monotonic() + 20
        while not (home / 'wayland-1').exists() and time.monotonic() < until:
            time.sleep(.05)
        if not (home / 'wayland-1').exists():
            sys.exit('sway did not start')
        yield env | dict(WAYLAND_DISPLAY='wayland-1', QT_QPA_PLATFORM='wayland', QSG_RHI_BACKEND='opengl',
                         LIBGL_ALWAYS_SOFTWARE='1', VK_DRIVER_FILES=str(LAVAPIPE))
    finally:
        sway.terminate()
        sway.wait()


def run(binary, config):
    with tempfile.TemporaryDirectory(prefix='dux-shell-') as home:
        env = dict(HOME=home, XDG_RUNTIME_DIR=home, PATH='/usr/bin:/bin', LANG='C.UTF-8', QT_QPA_PLATFORM='offscreen')
        session = compositor(Path(home), env) if config.read_text().startswith('// compositor') else contextlib.nullcontext(env)
        with session as env:
            try:
                p = sp.run([binary, '--no-color', '-p', config], env=env, stdout=sp.PIPE, stderr=sp.STDOUT, text=True, timeout=60)
            except sp.TimeoutExpired as e:
                sys.exit(f'{config.stem} does not quit:\n{(e.stdout or b"").decode()}')
    out = []
    for line in p.stdout.splitlines():
        # What the drivers say, and where it logs.
        if re.match(r'\s*(INFO|DEBUG|WARN|ERROR)\b', line) and not re.match(r'\s*INFO:', line):
            out.append(re.sub(r'\(0x[0-9a-f]+', '(AT', line).strip())
    if p.returncode:
        out.append(f'exit {p.returncode}')
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--record', type=Path)
    p.add_argument('--runtime', type=Path, default=HERE.parents[1] / 'target/release/dux-qt-runtime')
    p.add_argument('--here', type=Path, default=HERE, help='where the configs are')
    p.add_argument('names', nargs='*')
    a = p.parse_args()
    configs = [c for c in sorted(a.here.glob('*.qml')) if not a.names or c.stem in a.names]
    if missing := set(a.names) - {c.stem for c in configs}:
        p.error(f'no such config: {" ".join(sorted(missing))}')
    with cf.ThreadPoolExecutor(4) as pool:
        printed = list(pool.map(lambda c: run((a.record or a.runtime).absolute(), c), configs))
    bad = 0
    for config, lines in zip(configs, printed):
        out = config.with_suffix('.out')
        if a.record:
            out.write_text('\n'.join(lines) + '\n')
            continue
        diff = list(difflib.unified_diff(out.read_text().splitlines(), lines, 'Qt', 'ours', lineterm='', n=2))
        bad += bool(diff)
        print('\n'.join([f'{config.stem}: ' + ('differs' if diff else 'ok')] + diff))
    sys.exit(bad)


main()
