"""Compares what `run.py --use` wrote: the first step of each plugin after which ours shows or says something else than Qt.

    used.py WORK [ID…] [--turns 2] [--all]

What two runs of Qt don't have in common is no difference, nor what only some of ours have."""
import argparse, collections, json, re
from pathlib import Path

from noise import plain

TIME = re.compile(r'\d{1,2}:\d\d(:\d\d)?( ?[AP]M)?|\d+(\.\d+)? ?(ms|[KMG]i?B(/s)?|%)')
BOX = re.compile(r'\[(-?\d+), (-?\d+), (-?\d+), (-?\d+)\]')


def said(lines):
    return {'says ' + s for s in map(plain, lines) if s and not s.startswith('@@')}


def split(line):
    line = re.sub(r'\d{10,}', '<n>', TIME.sub('<time>', line))
    m = BOX.search(line)
    return (line[:m.start()] + line[m.end():], tuple(map(int, m.groups()))) if m else (line, None)


def lacks(some, others):
    """Those of `some` without one in `others` that is the same but for a pixel."""
    have = collections.defaultdict(list)
    for l in others:
        text, box = split(l)
        have[text].append(box)
    out = []
    for l in some:
        text, box = split(l)
        if '<time>' in text or box is None:
            near = bool(have[text])
        else:
            near = any(b and max(abs(x - y) for x, y in zip(b, box)) <= 1 for b in have[text])
        if not near:
            out.append(l)
    return out


def load(work, engine, turns, id):
    files = [work / f"{engine}-use{n if n > 1 else ''}" / id / 'steps.json' for n in range(1, turns + 1)]
    return [json.loads(f.read_text()) for f in files if f.exists()]


def told(step):
    # Qt calls a program by its whole path, ours by the name that was given.
    return sorted(said(step['said'])) + sorted({'calls ' + re.sub(r'^\S*/', '', c) for c in step['calls']})


def all_of(step):
    return step['shown'] + told(step)


def one(work, plugin, turns):
    qt, ours = load(work, 'qt', turns, plugin), load(work, 'ours', turns, plugin)
    if not qt or not ours:
        return None
    faults = [r.get('fault') for r in (*qt, *ours)]
    out = []
    # A timer may run a step earlier or later: what is said and called only has to be somewhere.
    every = {id(r): set().union(*(set(told(s)) for s in r['steps'])) for r in (*qt, *ours)}
    if any(faults) or len({r.get('loaded') for r in (*qt, *ours)}) > 1:
        out.append((-1, [], [f'fault {f}' for f in faults if f], [], ''))
    for i in range(min(len(r['steps']) for r in (*qt, *ours))):
        q, o = [r['steps'][i] for r in qt], [r['steps'][i] for r in ours]
        # In each of one engine's and in none of the other's.
        less, more = all_of(q[0]), all_of(o[0])
        for x in q[1:]:
            less = [l for l in less if l not in lacks(less, all_of(x))]
        for x in o[1:]:
            more = [l for l in more if l not in lacks(more, all_of(x))]
        for r, x in zip(ours, o):
            less = lacks(less, all_of(x) + unsettled(x, less) + [*every[id(r)]])
        for r, x in zip(qt, q):
            more = lacks(more, all_of(x) + unsettled(x, more) + [*every[id(r)]])
        # Only the run that looks for the places reads the settings on the way, all others at the end.
        a, b = [x.get('saved') for x in q], [x.get('saved') for x in o]
        if (i == len(qt[0]['steps']) - 1 or any(a) and any(b)) and not any(x == y for x in a for y in b):
            less, more = less + [f'saved {json.dumps(a[0], sort_keys=True)}'], more + [f'saved {json.dumps(b[0], sort_keys=True)}']
        if less or more:
            out.append((i, q[0]['do'], less, more, f"{q[0]['moving']}/{o[0]['moving']} move"))
    return out, len(qt[0]['steps'])


def unsettled(step, lines):
    """While something moves, the places of what is there are left out."""
    return [l for l in lines if step['moving'] and ' | ' in l and any(split(l)[0].split(' opacity')[0] == split(s)[0].split(' opacity')[0] for s in step['shown'])]


def main():
    p = argparse.ArgumentParser()
    p.add_argument('work', type=Path)
    p.add_argument('only', nargs='*')
    p.add_argument('--turns', type=int, default=1)
    p.add_argument('--all', action='store_true', help='every step that differs, in full')
    p.add_argument('--lines', type=int, default=6)
    a = p.parse_intermixed_args()
    ids = a.only or [q['id'] for q in json.loads((a.work / 'plugins.json').read_text())]
    ran, same, steps, differ = 0, 0, 0, 0
    for id in ids:
        r = one(a.work, id, a.turns)
        if r is None:
            continue
        found, count = r
        ran, steps, same, differ = ran + 1, steps + count, same + (not found), differ + len(found)
        for i, do, less, more, moving in found if a.all else found[:1]:
            most = 10 ** 6 if a.all else a.lines
            print(f'\n{id} step {i} of {count}, {len(found)} differ, {moving}: {json.dumps(do)[:160]}')
            print('\n'.join([f'  - {l[:230]}' for l in less[:most]] + [f'  + {l[:230]}' for l in more[:most]]))
            if len(less) > most or len(more) > most:
                print(f'  … {len(less)} and {len(more)} lines')
    print(f'\n{ran} plugins, {same} the same in every step; {differ} of {steps} steps differ')


main()
