"""Counts the QML types, properties and JS features that plugins use and our apps don't. See README.md."""
import argparse, collections, json, re
from pathlib import Path

TOKEN = re.compile(r'''//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`|[A-Za-z_$][\w$]*|\d[\w.]*|=>|\?\?=|\?\?|\?\.|\*\*|\.\.\.|[<>]{2,3}=?|&&=|\|\|=|[-+*/%&|^!=<>]=+|\s+|.''', re.S)
REGEX_BEFORE = {'(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '=>', 'return', '&&', '||', 'typeof', 'case'}


def tokens(text):
    out, at = [], 0
    while at < len(text):
        if text[at] == '/' and text[at:at + 2] not in ('//', '/*') and (not out or out[-1] in REGEX_BEFORE):
            m = re.compile(r'/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n\[])+/[a-z]*').match(text, at)
            if m:
                out.append(m[0])
                at = m.end()
                continue
        m = TOKEN.match(text, at)
        at = m.end()
        t = m[0]
        if not t.isspace() and not t.startswith(('//', '/*')):
            out.append(t)
    return out


def scan(file, found):
    text = file.read_text(errors='replace')
    js = file.suffix != '.qml'
    t = tokens(text)
    for m in re.finditer(r'^\s*import\s+([A-Z][\w.]*|"[^"]*\.m?js")', text, re.M):
        found['module'].add(m[1] if m[1][0] != '"' else 'a script (.%s)' % m[1].strip('"').rsplit('.', 1)[1])
    for m in re.finditer(r'^\s*(?:\.|//@\s*|)pragma\s+(\w+)', text, re.M):
        found['module'].add('pragma ' + m[1])
    # Each brace is an object of a type or anything else, which is JavaScript.
    stack = ['js'] if js else []
    i = 0
    while i < len(t):
        x = t[i]
        before = t[i - 1] if i else ''
        inside = stack[-1] if stack else None
        if x == '{':
            name = None
            if inside != 'js' and re.match(r'[A-Z]', before):
                name = before
            elif inside != 'js' and i > 2 and t[i - 2] == 'on' and re.match(r'[A-Z]', t[i - 3]):
                name = t[i - 3]
            elif inside not in ('js', None) and re.match(r'[a-z]', before) and t[i - 2] not in (':', ')'):
                name = f'{inside}.{before}'  # a group: `font { … }`
            elif re.match(r'[A-Z]', before) and i > 1 and t[i - 2] == ':':
                name = before
            if name and '.' not in name:
                found['type'].add(name)
            stack.append(name or 'js')
        elif x == '}':
            if stack:
                stack.pop()
        elif inside not in ('js', None) and re.match(r'[A-Za-z_]', x) and before not in ('.', 'property', 'signal', 'function', 'import'):
            # `a.b.c:` at the start of a binding.
            j, path = i, [x]
            while j + 2 < len(t) and t[j + 1] == '.' and re.match(r'[\w$]+$', t[j + 2]):
                path.append(t[j + 2])
                j += 2
            if j + 1 < len(t) and t[j + 1] == ':' and starts(t, i):
                name = '.'.join(path)
                if path[0][0].isupper():
                    if len(path) > 1:
                        found['attached'].add(name)
                elif name != 'id' and not declared(t, i):
                    found['property'].add(f'{inside}.{name}')
                i = j + 2
                continue
        note(t, i, found)
        i += 1


def starts(t, i):
    b = t[i - 1]
    return b in ('{', '}', ';', ']', ')') or not re.match(r'[.?&|=+\-*/<>,(\[!:]|=>', b)


def declared(t, i):
    """`property int x: 1`."""
    return 'property' in t[max(0, i - 5):i] or t[i - 1] == 'alias'


def note(t, i, found):
    x, before, after = t[i], t[i - 1] if i else '', t[i + 1] if i + 1 < len(t) else ''
    if x == 'Qt' and after == '.' and i + 2 < len(t):
        found['Qt'].add('Qt.' + t[i + 2])
    elif re.match(r'[A-Z]\w+$', x) and after == '.' and before != '.' and i + 2 < len(t) and re.match(r'\w', t[i + 2]):
        found['static'].add(f'{x}.{t[i + 2]}')
    elif before in ('.', '?.') and after == '(' and re.match(r'[a-z]', x):
        found['method'].add(x)
    elif x == 'new' and re.match(r'[A-Z]', after):
        found['syntax'].add('new ' + after)
    elif x in ('async', 'await', 'yield', 'class', 'extends', 'with', 'debugger', 'instanceof', 'delete', 'void', 'var', 'let', 'const', 'switch', 'do', 'while', 'throw', 'try', 'typeof', 'in', 'of', 'eval') and before != '.' and after != ':':
        found['syntax'].add(x)
    elif x in ('=>', '??', '??=', '&&=', '||=', '?.', '**', '...', '>>>', '**='):
        found['syntax'].add(x)
    elif x[0] == '`':
        found['syntax'].add('template')
    elif x[0] == '/' and len(x) > 2:
        flags = x.rsplit('/', 1)[1]
        found['syntax'].update('regex flag ' + f for f in flags)
        for what, mark in (('lookbehind', r'\(\?<[=!]'), ('lookahead', r'\(\?[=!]'), ('named group', r'\(\?<\w'), ('unicode class', r'\\p\{')):
            if re.search(mark, x):
                found['syntax'].add('regex ' + what)
    elif x == '[' and before in ('const', 'let', 'var'):
        found['syntax'].add('array pattern')
    elif x == '{' and before in ('const', 'let', 'var'):
        found['syntax'].add('object pattern')
    elif x == 'function' and after == '*':
        found['syntax'].add('generator')
    elif x == 'catch' and after == '{':
        found['syntax'].add('catch without a name')
    elif re.match(r'\d', x) and x[-1] == 'n' and not x.startswith('0x'):
        found['syntax'].add('bigint')


def gather(folder):
    found = collections.defaultdict(set)
    for f in folder.rglob('*'):
        if f.suffix in ('.qml', '.js', '.mjs') and f.is_file() and not f.is_symlink() and f.stat().st_size < 2e6 and 'node_modules' not in f.parts:
            scan(f, found)
    own = {f.stem for f in folder.rglob('*.qml')}
    return found, own


def main():
    p = argparse.ArgumentParser()
    p.add_argument('work', type=Path, help='with plugins/ and plugins.json of run.py')
    p.add_argument('apps', type=Path, nargs='+')
    p.add_argument('--least', type=int, default=1)
    a = p.parse_args()
    ours, own = collections.defaultdict(set), set()
    for app in a.apps:
        f, o = gather(app)
        own |= o
        for k, v in f.items():
            ours[k] |= v
    counts = collections.defaultdict(collections.Counter)
    who = collections.defaultdict(list)
    for q in json.loads((a.work / 'plugins.json').read_text()):
        found, mine = gather(a.work / 'plugins' / q['entry'])
        for kind, names in found.items():
            for n in names:
                head = n.split('.')[0].removeprefix('new ')
                if kind in ('type', 'property', 'static', 'attached') and (head in mine or head in own):
                    continue
                if n not in ours[kind]:
                    counts[kind][n] += 1
                    who[kind, n].append(q['id'])
    out = {k: [[n, c, who[k, n][:6]] for n, c in v.most_common() if c >= a.least] for k, v in counts.items()}
    (a.work / 'uses.json').write_text(json.dumps(out, indent=1))
    for k, v in out.items():
        print(f'== {k}: {len(v)}')
        print(', '.join(f'{n} {c}' for n, c, _ in v[:90]))


main()
