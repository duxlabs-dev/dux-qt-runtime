"""Runs in the container: drives one shell through a batch of plugins and takes the pictures. See README.md."""
import json, os, re, shutil, signal, subprocess as sp, sys, time
from pathlib import Path

ENGINE, OUT, BOX = sys.argv[1], Path('/out'), Path('/box')
ORACLE = os.environ['ORACLE']
BIN = {'qt': f'{ORACLE}/build/src/dux-qt-runtime', 'ours': '/opt/rune'}[ENGINE]
HOME, RUN = Path('/tmp/Alex'), Path('/tmp/dux-nest')
ARCH, DRIVERS = os.uname().machine, Path('/usr/share/vulkan/icd.d')
LAVAPIPE = next((p for p in (DRIVERS / f'lvp_icd.{ARCH}.json', DRIVERS / 'lvp_icd.json') if p.exists()), None)
SETTLE, REST = 14, float(os.environ.get('REST', '.7'))


class Gone(Exception):
    pass


class Shell:
    Gone = Gone

    def __init__(self, log):
        self.log, self.procs, self.client = log, [], None
        base = dict(HOME=str(HOME), USER='alex', LOGNAME='alex', LANG='C.UTF-8', TZ='UTC', XDG_RUNTIME_DIR=str(RUN),
                    XDG_DATA_HOME=str(HOME / '.local/share'), XDG_DATA_DIRS='/usr/share', XDG_CONFIG_HOME=str(HOME / '.config'),
                    XDG_CACHE_HOME=str(HOME / '.cache'), XDG_STATE_HOME=str(HOME / '.local/state'), XDG_CURRENT_DESKTOP='sway',
                    DBUS_SESSION_BUS_ADDRESS=os.environ['DBUS_SESSION_BUS_ADDRESS'],
                    DBUS_SYSTEM_BUS_ADDRESS=os.environ['DBUS_SESSION_BUS_ADDRESS'], PIPEWIRE_RUNTIME_DIR=str(RUN),
                    LD_LIBRARY_PATH=f'/sway/lib/{ARCH}-linux-gnu:/sway/lib', LIBGL_ALWAYS_SOFTWARE='1', LP_NUM_THREADS='3',
                    VK_DRIVER_FILES=str(LAVAPIPE), WAYLAND_DISPLAY='wayland-1')
        self.tools = base | dict(PATH='/drv/bin:/sway/bin')
        self.env = base | dict(PATH='/usr/bin', QT_QPA_PLATFORM='wayland', QT_WAYLAND_DISABLE_WINDOWDECORATION='1',
                               QSG_RHI_BACKEND='opengl', DMS_DISABLE_HOT_RELOAD='1', QS_ICON_THEME='Adwaita',
                               LD_PRELOAD='/stub/clock')
        # Qt can't draw into buffers of its own without a graphics card, and the shell sizes its windows by whether it does.
        self.env['QS_DISABLE_RENDER_CONTROL'] = '1'
        self.env['WALK_SOCKET'] = str(RUN / 'walk.sock')
        del self.env['LD_LIBRARY_PATH']

    def start(self, cmd, env):
        p = sp.Popen(cmd, env=env, cwd=HOME, stdin=sp.DEVNULL, stdout=self.log, stderr=self.log)
        self.procs.append(p)
        return p

    def desktop(self):
        RUN.mkdir(mode=0o700, exist_ok=True)
        Path('/tmp/sway.conf').write_text('output HEADLESS-1 mode 1600x1000@60Hz bg #242833 solid_color\nxwayland disable\n'
                                          'seat seat0 hide_cursor 100\ndefault_border none\ndefault_floating_border none\n'
                                          'for_window [app_id=".*"] floating enable, move position center\n')
        quiet = self.tools | dict(WLR_BACKENDS='headless', WLR_RENDERER='pixman', WLR_HEADLESS_OUTPUTS='1', WLR_LIBINPUT_NO_DEVICES='1')
        with open('/tmp/desktop.log', 'wb') as log:
            for cmd in (['pipewire'], ['sway', '--unsupported-gpu', '-c', '/tmp/sway.conf']):
                sp.Popen(cmd, env=quiet, cwd=HOME, stdin=sp.DEVNULL, stdout=log, stderr=log)
        for _ in range(200):
            if (RUN / 'wayland-1').exists() and list(RUN.glob('sway-ipc.*.sock')):
                break
            time.sleep(.05)
        # Without a keyboard no field shows that it has the focus. In milliseconds: it goes when this ends.
        with open('/tmp/keyboard.log', 'wb') as log:
            if os.environ.get('PASS') != 'use':
                sp.Popen(['/inject', 'layout', 'us', ',', 'sleep', '36000000'], env=self.tools, cwd=HOME, stdin=sp.DEVNULL, stdout=log, stderr=log)
        self.env['SWAYSOCK'] = self.tools['SWAYSOCK'] = str(next(RUN.glob('sway-ipc.*.sock')))

    def home(self, plugins):
        shutil.rmtree(HOME, ignore_errors=True)
        for d in ('.config/dms/plugins', '.local/state/dms', '.local/share', '.cache'):
            (HOME / d).mkdir(parents=True, exist_ok=True)
        for m in ('.firstlaunch', '.changelog-2.3'):
            (HOME / '.config/dms' / m).touch()
        (HOME / '.local/state/dms/session.json').write_text(json.dumps({'wallpaperPath': '#26303a'}))
        for p in plugins:
            shutil.copytree(f"/plugins/{p['entry']}", HOME / '.config/dms/plugins' / p['id'], symlinks=True)
            if os.environ.get('PASS') == 'left':
                instrument(HOME / '.config/dms/plugins' / p['id'])

    def boot(self):
        self.client = self.start([BIN, '--no-color', '-p', '/box/config/shell.qml'], self.env)
        until = time.monotonic() + 60
        while time.monotonic() < until:
            if self.client.poll() is not None:
                raise Gone(f'exited {self.client.returncode} at the start')
            try:
                if self.probe('state', 'none'):
                    break
            except (sp.TimeoutExpired, sp.CalledProcessError):
                time.sleep(.3)
        else:
            raise Gone('no answer to calls')
        time.sleep(3)

    def call(self, *args, timeout=25):
        env = {k: v for k, v in self.env.items() if k != 'LD_PRELOAD'}
        r = sp.run([BIN, '--no-color', 'ipc', '--pid', str(self.client.pid), 'call', *args], env=env, cwd=HOME,
                   stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.DEVNULL, timeout=timeout, check=True, text=True)
        return r.stdout.strip()

    def probe(self, *args):
        return self.call('probe', *args)

    def state(self, plugin):
        return json.loads(self.probe('state', plugin))

    def enable(self, id, pause=.2):
        self.probe('enable', id)
        for _ in range(20):
            state = self.state(id)
            if state['outcome'] != 'waiting':
                break
            time.sleep(pause)
        return state

    def fault(self, id, done, log, e):
        time.sleep(.3)
        code = self.client.poll()
        done['fault'] = f'exited {code}' if code is not None else f'{type(e).__name__}: {str(e)[-300:]}'
        log.write(f"\n@@ {id} FAULT {done['fault']}\n".encode())
        raise Gone(done['fault'])

    def grab(self, *args):
        return sp.check_output(['/sway/bin/grim', *args, '-'], env=self.tools, timeout=20, stderr=sp.DEVNULL)

    def picture(self, file, area=()):
        last = None
        for _ in range(SETTLE):
            now = self.grab('-s', '0.2', '-t', 'ppm')
            if last and len(last) == len(now) and sum(abs(x - y) > 6 for x, y in zip(last, now)) < 60:
                break
            last = now
            time.sleep(.12)
        file.write_bytes(self.grab(*area, '-t', 'png', '-l', '3'))

    def end(self):
        if self.client and self.client.poll() is None:
            self.client.terminate()
            try:
                self.client.wait(4)
            except sp.TimeoutExpired:
                self.client.kill()
                self.client.wait()


def examine(shell, plugin, log):
    id, out, done = plugin['id'], OUT / plugin['id'], {}
    out.mkdir(exist_ok=True)

    def mark(step):
        log.write(f'\n@@ {id} {step}\n'.encode())
        if shell.client.poll() is not None:
            raise Gone(f'exited {shell.client.returncode}')

    def shot(name, wait=REST, area=()):
        time.sleep(wait)
        shell.picture(out / f'{name}.png', area)
    top = ('-g', '0,0 1600x64')

    def close(then=.45):
        shell.probe('clear')
        time.sleep(then)

    try:
        mark('enable')
        state = shell.enable(id)
        done['enabled'] = state
        if state['loaded']:
            surfaces = state['surfaces']
            if 'daemon' in surfaces:
                mark('daemon')
                shot('daemon')
            if 'widget' in surfaces:
                mark('bar')
                shell.probe('bars', id)
                shot('bar', area=top)
                done['bar'] = shell.state(id)['bar']
                mark('popout')
                done['popout'] = shell.probe('popout', id)
                shot('popout')
                done['popout shown'] = shell.state(id)['popout']
                close()
            if plugin['settings']:
                mark('settings')
                shell.probe('settings', id)
                shot('settings', 1.3)
                close()
            if 'widget' in surfaces and plugin['controls']:
                mark('controls')
                shell.probe('controls', id)
                shell.call('control-center', 'open')
                shot('controls', 1)
                close()
            if 'desktop' in surfaces:
                mark('desktop')
                shell.probe('place', id)
                shot('desktop')
                close()
            if 'launcher' in surfaces:
                mark('launcher')
                shell.call('spotlight', 'openQuery', (state['trigger'] or '') + 'a')
                shot('launcher', 1.2)
                close()
            if 'dash' in surfaces:
                mark('dash')
                shell.call('dash', 'open', 'plugin_' + id)
                shot('dash', 1)
                shell.call('dash', 'close')
                close()
            if 'dashCard' in surfaces:
                mark('card')
                shell.probe('card', id)
                shell.call('dash', 'open', 'overview')
                shot('card', 1)
                shell.call('dash', 'close')
                close()
            mark('reload')
            done['reload'] = shell.probe('reload', id)
            # A startup check can have it wait.
            for _ in range(20):
                if shell.state(id)['loaded']:
                    break
                time.sleep(.2)
            if 'widget' in surfaces:
                shot('again', area=top)
                done['bar again'] = shell.state(id)['bar']
            mark('disable')
            shell.probe('bars', '')
            done['disable'] = shell.probe('disable', id)
        shell.probe('bars', '')
        shell.probe('toasts')
        shot('after', .5)
        done['left'] = {k: v for k, v in shell.state(id).items() if k in ('loaded', 'held', 'bar', 'globals', 'saved')}
        mark('end')
    except (Gone, sp.TimeoutExpired, sp.CalledProcessError, json.JSONDecodeError) as e:
        shell.fault(id, done, log, e)
    finally:
        (out / 'result.json').write_text(json.dumps(done, indent=1))


MARK = re.compile(r'@(made|gone) (\S+)')
CYCLES = 5


def instrument(folder):
    """Has the root of each document tell when it is made and destroyed."""
    for f in folder.rglob('*.qml'):
        text = f.read_text(errors='replace')
        end = text.rstrip().rfind('}')
        first = re.search(r'^\s*import\s', text, re.M)
        if end < 0 or not first or re.search(r'^\s*Component\s*\{', text, re.M):
            continue
        name = str(f.relative_to(folder)).replace(' ', '_')
        hook = (f'\nproperty Mark__.QtObject mark__: Mark__.QtObject {{ Mark__.Component.onCompleted: console.log("@made {name}"); '
                f'Mark__.Component.onDestruction: console.log("@gone {name}") }}\n')
        f.write_text(text[:first.start()] + '\nimport QtQml as Mark__\n' + text[first.start():end] + hook + text[end:])


def memory(pid):
    """What the process alone holds, in KiB."""
    return sum(int(l.split()[1]) for l in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
               if l.startswith(('Private_', 'Swap:')))


def leftovers(shell, plugin, log):
    """Switches a plugin on and off, and tells what is still there afterwards."""
    id, out, done = plugin['id'], OUT / plugin['id'], {}
    out.mkdir(exist_ok=True)

    def written():
        return (OUT / 'log').read_text(errors='replace')

    try:
        log.write(f'\n@@ {id} left\n'.encode())
        start, sizes = len(written()), []
        for n in range(CYCLES + 1):
            state = shell.enable(id, .1)
            if not state['loaded']:
                break
            if 'widget' in state['surfaces']:
                shell.probe('bars', id)
                time.sleep(.35)
                if n == 0:
                    shell.probe('popout', id)
                    time.sleep(.5)
                    shell.probe('clear')
                    time.sleep(.4)
            else:
                time.sleep(.25)
            shell.probe('bars', '')
            shell.probe('disable', id)
            time.sleep(.3)
            if n in (0, CYCLES):
                shell.probe('toasts')
                time.sleep(1)
                shell.probe('collect')
                time.sleep(.3)
                sizes.append(memory(shell.client.pid))
        done['loaded'] = state['loaded']
        done['memory'] = sizes
        calls, now = Path('/calls/log').stat().st_size, len(written())
        time.sleep(3)
        done['calls after'] = Path('/calls/log').read_bytes()[calls:].decode(errors='replace')[:2000]
        text = written()
        done['lines after'] = [l for l in text[now:].splitlines() if l.strip()][:20]
        made = {}
        for kind, name in MARK.findall(text[start:]):
            made.setdefault(name, [0, 0])[kind == 'gone'] += 1
        done['documents'] = made
        shell.state(id)
    except (Gone, sp.TimeoutExpired, sp.CalledProcessError, json.JSONDecodeError) as e:
        shell.fault(id, done, log, e)
    finally:
        (out / 'result.json').write_text(json.dumps(done, indent=1))


def files(shell, plugin, log):
    """Loads each document of a plugin, also those that nothing opened, and makes no object of it."""
    id, out = plugin['id'], OUT / plugin['id']
    out.mkdir(exist_ok=True)
    log.write(f'\n@@ {id} files\n'.encode())
    folder = HOME / '.config/dms/plugins' / id
    all, wrong = sorted(folder.rglob('*.qml')), {}
    try:
        for i in range(0, len(all), 40):
            wrong |= json.loads(shell.call('probe', 'files', '\n'.join(f.as_uri() for f in all[i:i + 40]), timeout=60))
    except (sp.TimeoutExpired, sp.CalledProcessError, json.JSONDecodeError) as e:
        wrong['fault'] = str(e)[-300:]
        raise Gone(wrong['fault'])
    finally:
        (out / 'result.json').write_text(json.dumps({'files': len(all), 'wrong': {k.replace(folder.as_uri() + '/', ''): v for k, v in wrong.items()}}, indent=1))


def main():
    look = {'left': leftovers, 'files': files}.get(os.environ.get('PASS'), examine)
    if os.environ.get('PASS') == 'use':
        # The walks' driver has a keyboard of its own.
        sys.path.insert(0, '/box')
        from use import use as look
    plugins = json.loads(Path('/out/batch.json').read_text())
    HOME.mkdir(exist_ok=True)
    with open('/out/log', 'ab', buffering=0) as log:
        shell = Shell(log)
        shell.desktop()
        rest = plugins
        while rest:
            shell.home(rest)
            Path('/calls/log').touch()
            try:
                shell.boot()
                if look is examine:
                    shell.picture(OUT / '_start.png')
                for p in rest:
                    look(shell, p, log)
                rest = []
            except (Gone, sp.SubprocessError) as e:
                if not (OUT / rest[0]['id'] / 'result.json').exists():
                    (OUT / rest[0]['id']).mkdir(exist_ok=True)
                    (OUT / rest[0]['id'] / 'result.json').write_text(json.dumps({'fault': str(e)}))
                rest = [p for p in rest if not (OUT / p['id'] / 'result.json').exists()]
            finally:
                shell.end()


if __name__ == '__main__':
    main()
