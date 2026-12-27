"""Runs in the container: uses a plugin as a person would, and writes down what is shown after each step. See README.md.

The first run of Qt looks for what can be clicked and typed into. All others do the same at the same places."""
import json, socket, subprocess as sp, time
from pathlib import Path

STEPS = 8
SOCKET = '/tmp/dux-nest/walk.sock'
LEFT, RIGHT, MIDDLE = 272, 273, 274
KEYS = {c: 16 + i for i, c in enumerate('qwertyuiop')} | {c: 30 + i for i, c in enumerate('asdfghjkl')} | {c: 44 + i for i, c in enumerate('zxcvbnm')}
KEYS |= {c: 2 + i for i, c in enumerate('1234567890')} | {' ': 57, 'enter': 28, 'tab': 15, 'esc': 1, 'down': 108, 'end': 107}
# Where each window has something to click, to type into or to scroll. `mine` tells whether it is of a plugin's settings.
TARGETS = '''(() => {
    const out = [];
    const name = i => String(i).replace(/(_QMLTYPE_\\d+|_QML_\\d+|\\().*/, "");
    function place(shell, top) {
        const a = shell?.anchors, m = shell?.margins;
        if (!a || !m) return null;
        const along = (from, to, low, high, size, all) => from && to || from ? low : to ? all - size - high : (all - size) / 2;
        return [along(a.left, a.right, m.left, m.right, top.width, 1600), along(a.top, a.bottom, m.top, m.bottom, top.height, 1000)];
    }
    function walk(item, clip, opacity, mine, of) {
        if (!item.visible || !item.enabled) return;
        opacity *= item.opacity;
        if (opacity < 0.05) return;
        const p = item.mapToItem(null, 0, 0), q = item.mapToItem(null, item.width, item.height);
        const r = [Math.max(p.x, clip[0]), Math.max(p.y, clip[1]), Math.min(q.x, clip[2]), Math.min(q.y, clip[3])];
        const seen = r[2] - r[0] > 3 && r[3] - r[1] > 3;
        if (item.pluginService !== undefined || /Popup|Overlay/.test(name(item))) mine = true;
        const kind = item.containsMouse !== undefined && item.acceptedButtons !== undefined ? (item.acceptedButtons & 1 ? "click" : "")
            : item.cursorPosition !== undefined && item.readOnly === false ? "field"
            : item.contentHeight > item.height + 2 && item.interactive && item.flicking !== undefined ? "scroll" : "";
        if (seen && kind) out.push({ kind: kind, box: r, mine: mine, where: of.where, title: of.title, size: of.size, at: of.at, like: name(item.parent) + Math.round(item.width) + "x" + Math.round(item.height) });
        if (item.clip) { if (!seen) return; clip = r; }
        for (const child of item.children) walk(child, clip, opacity, mine, of);
    }
    for (const p of probes) {
        if (!p.win || !p.win.visible) continue;
        let top = p;
        while (top.parent) top = top.parent;
        walk(top, [0, 0, top.width, top.height], 1, false, { where: p.where, title: p.win.title ?? "", size: [top.width, top.height], at: place(p.shell, top) });
    }
    return out;
})()'''.replace('\n', ' ')


class Link:
    """The probes in the shell's windows, and the pointer and the keyboard."""
    def __init__(self, shell):
        self.shell = shell
        for _ in range(100):
            self.socket = socket.socket(socket.AF_UNIX)
            try:
                self.socket.connect(SOCKET)
                break
            except OSError:
                time.sleep(.1)
        self.socket.settimeout(20)
        self.answers = self.socket.makefile()
        # It refuses a compositor that is not in the folder it is told.
        runs = Path('/tmp/w/runs')
        if not runs.exists():
            runs.parent.mkdir()
            runs.symlink_to('/tmp/dux-nest')
        self.driver = sp.Popen(['/walkdrive'], env=shell.tools | {'WAYLAND_DISPLAY': str(runs / 'wayland-1'), 'WALK_DIR': '/tmp/w'},
                               stdin=sp.PIPE, stdout=sp.PIPE, stderr=shell.log, text=True)

    def ask(self, line):
        self.socket.sendall(line.encode() + b'\n')
        answer = json.loads(self.answers.readline())
        if isinstance(answer, dict) and 'error' in answer:
            raise RuntimeError(answer)
        return answer

    def say(self, line):
        self.driver.stdin.write(line + '\n')
        self.driver.stdin.flush()
        self.driver.stdout.readline()

    def move(self, x, y):
        self.say(f'move {x} {y} 1600 1000')

    def do(self, action):
        what, *rest = action
        if what in ('click', 'move', 'wheel'):
            # From beside it, so that it enters.
            self.move(rest[0] + 3, rest[1] + 2)
            self.say('sleep 30')
            self.move(rest[0], rest[1])
            self.say('sleep 60')
            if what == 'click':
                self.say(f'press {rest[2]}')
                self.say('sleep 50')
                self.say(f'release {rest[2]}')
            elif what == 'wheel':
                self.say(f'wheel {rest[2]}')
        elif what == 'type':
            for k in rest:
                self.say(f'down {KEYS[k]} 0')
                self.say(f'up {KEYS[k]} 0')
                self.say('sleep 25')
        elif what == 'wait':
            time.sleep(*rest)
        elif what == 'probe':
            self.shell.probe(*rest)
        elif what == 'call':
            self.shell.call(*rest)

    def settle(self, seconds=2.6, quiet=.3):
        """What stays as it is, and how many things don't."""
        begun = since = time.monotonic()
        seen, last = [], None
        while time.monotonic() - begun < seconds:
            now = lines(self.ask('dump'))
            if now != last:
                last, since = now, time.monotonic()
            elif time.monotonic() - since > quiet:
                return now, 0
            seen.append((time.monotonic(), now))
            time.sleep(.06)
        late = [n for t, n in seen if t > seen[-1][0] - .8]
        stays = [l for l in late[-1] if all(l in n for n in late)]
        return stays, len(late[-1]) - len(stays)

    def places(self):
        """Where sway has the windows, by title."""
        windows = []

        def go(node):
            if node.get('app_id') or node.get('pid') and node['type'] in ('con', 'floating_con'):
                windows.append((node['name'], node['rect']))
            for n in node['nodes'] + node['floating_nodes']:
                go(n)
        go(json.loads(sp.check_output(['/sway/bin/swaymsg', '-r', '-t', 'get_tree'], env=self.shell.tools, timeout=10)))
        return windows

    def targets(self):
        found = self.ask(TARGETS)
        windows = self.places()
        out = []
        for t in found:
            at = next(((r['x'], r['y']) for name, r in windows if t['title'] and name and name.startswith(t['title'])), None)
            at = at or t['at']
            if not at:
                continue
            x0, y0, x1, y1 = t['box']
            w, h = x1 - x0, y1 - y0
            # What only closes something when clicked beside it.
            edges = x0 <= 0 or y0 <= 0 or x1 >= t['size'][0] or y1 >= t['size'][1]
            if t['kind'] == 'click' and (w * h > .5 * t['size'][0] * t['size'][1] or edges and t['size'] == [1600, 1000]):
                continue
            x = x0 + w * (.3 if w > 8 * h else .5)
            out.append(t | {'x': int(at[0] + x), 'y': int(at[1] + y0 + h / 2)})
        return [t for t in out if 0 <= t['x'] < 1600 and 0 <= t['y'] < 1000]


def lines(windows):
    out = []
    for w in windows:
        f = w['focus']
        head = w['where'].split(':')[0]
        out.append(f"{head} | window {[round(v) for v in w['size']]} {w['title']!r}" + (' active' if w['active'] else ''))
        if f:
            out.append(f"{head} | focus {[round(v) for v in f['box']]} {f.get('text', '')!r} {f.get('cursor', '')} {f.get('sel', '')!r}")
        for i in w['items']:
            i = dict(i)
            box, kind = [round(v) for v in i.pop('box')], i.pop('kind')
            # A cursor blinks.
            if kind == 'rect' and box[2] <= 2 and 10 <= box[3] <= 30:
                continue
            i.pop('focus', None)
            out.append(f'{head} | {kind} {box} ' + ' '.join(f'{k}={v!r}' for k, v in i.items() if v not in ('', False, None)))
    return out


def use(shell, plugin, log):
    id, out = plugin['id'], Path('/out') / plugin['id']
    out.mkdir(exist_ok=True)
    before = Path('/qt') / id / 'steps.json'
    script = [s['do'] for s in json.loads(before.read_text())['steps']] if before.exists() else None
    steps, done = [], {}
    if getattr(shell, 'link', None) is None or shell.link.at != shell.client.pid:
        shell.link = Link(shell)
        shell.link.at = shell.client.pid
    link, logged, called = shell.link, Path('/out/log'), Path('/calls/log')

    def step(*actions):
        """Does it, and writes down what came of it."""
        a, b = logged.stat().st_size, called.stat().st_size
        for action in actions:
            link.do(action)
        link.say('sleep 120')
        shown, moving = link.settle()
        said = logged.read_bytes()[a:].decode(errors='replace').splitlines()
        calls = called.read_bytes()[b:].decode(errors='replace').splitlines()
        steps.append({'do': actions, 'shown': shown, 'moving': moving, 'said': said, 'calls': calls})
        if shell.client.poll() is not None:
            raise shell.Gone(f'exited {shell.client.returncode}')

    def state():
        steps[-1]['saved'] = shell.state(id)['saved']

    def names():
        return {w['where'] for w in link.ask('dump')}

    def there(old, only, scrolls=False):
        # The bar goes on in the window of a popout.
        return [t for t in link.targets() if t['where'] not in old and t['y'] > 50 and (t['mine'] or not only) and (t['kind'] == 'scroll') == scrolls]

    def visit(old, open, only=False):
        """Clicks and types in the windows that weren't there before, or only in a plugin's part of them."""
        used, like = set(), {}
        for _ in range(STEPS):
            found = there(old, only)
            if not found:
                step(*open)
                found = there(old, only)
            found = [t for t in found if (t['where'], t['x'] // 4, t['y'] // 4) not in used]
            if not found:
                break
            t = min(found, key=lambda t: (like.get(t['like'], 0), t['kind'] != 'field', t['y'], t['x']))
            like[t['like']] = like.get(t['like'], 0) + 1
            used.add((t['where'], t['x'] // 4, t['y'] // 4))
            step(['click', t['x'], t['y'], LEFT], *([['type', 'end', 'a', '1', 'enter']] if t['kind'] == 'field' else []))
        for t in there(old, only, True)[:2]:
            step(['wheel', t['x'], t['y'], 2])
        step(['type', 'tab', 'tab'])

    try:
        log.write(f'\n@@ {id} use\n'.encode())
        now = shell.enable(id)
        done['loaded'], surfaces = now['loaded'], now['surfaces']
        if now['loaded'] and script is not None:
            for actions in script:
                step(*actions)
            if steps:
                state()
        elif now['loaded']:
            old = names()
            if 'widget' in surfaces:
                step(['move', 800, 700], ['probe', 'bars', id])
                bar = shell.state(id)['bar']
                if bar and bar[0] > 0:
                    x, y = widget(link, bar)
                    step(['move', x, y])
                    step(['click', x, y, LEFT])
                    visit(old, [['probe', 'clear'], ['click', x, y, LEFT]])
                    step(['probe', 'clear'], ['move', 800, 700])
                    step(['click', x, y, RIGHT])
                    step(['type', 'esc'], ['probe', 'clear'])
                    step(['wheel', x, y, 1], ['wheel', x, y, 1])
                    step(['click', x, y, MIDDLE])
                    step(['probe', 'clear'], ['move', 800, 700])
            if plugin['settings']:
                open = [['probe', 'clear'], ['probe', 'settings', id], ['wait', 1.5]]
                step(*open)
                visit(old, open, True)
                step(['probe', 'clear'], ['move', 800, 700])
                state()
            if 'desktop' in surfaces:
                step(['probe', 'place', id])
                visit(old, [['probe', 'clear'], ['probe', 'place', id]])
                if plugin['settings']:
                    open = [['probe', 'clear'], ['probe', 'place', id], ['probe', 'placed'], ['wait', 1.5]]
                    step(*open)
                    visit(old, open, True)
                step(['probe', 'clear'], ['move', 800, 700])
                state()
            if 'launcher' in surfaces:
                step(['call', 'spotlight', 'openQuery', (now['trigger'] or '') + 'a'])
                step(['type', 'down'])
                step(['type', 'enter'])
                step(['probe', 'clear'])
            if 'dash' in surfaces:
                step(['call', 'dash', 'open', 'plugin_' + id])
                visit(old, [['call', 'dash', 'open', 'plugin_' + id]])
                step(['call', 'dash', 'close'], ['probe', 'clear'])
            if steps:
                state()
        shell.probe('bars', '')
        shell.probe('disable', id)
        shell.probe('toasts')
    except (shell.Gone, OSError, ValueError, RuntimeError, sp.SubprocessError) as e:
        shell.fault(id, done, log, e)
    finally:
        done['steps'] = steps
        (out / 'steps.json').write_text(json.dumps(done))
        (out / 'result.json').write_text(json.dumps({k: v for k, v in done.items() if k != 'steps'}))


def widget(link, size):
    """The middle of the plugin's widget: the only one at the left of the bar."""
    found = [t for t in link.targets() if t['kind'] == 'click' and t['y'] < 64 and t['x'] < 800]
    first = min(found, key=lambda t: (t['x'], -t['box'][2] + t['box'][0]), default=None)
    return (first['x'], first['y']) if first else (12 + size[0] // 2, 26)
