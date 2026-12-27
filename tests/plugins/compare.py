"""Compares what run.py wrote for Qt and for ours, plugin by plugin. See README.md. Needs OpenCV for the pictures."""
import argparse, collections, concurrent.futures as cf, csv, json, os, re, sys
from pathlib import Path

os.environ['OPENBLAS_NUM_THREADS'] = '1'
import cv2 as cv
import numpy as np
from noise import plain

cv.setNumThreads(1)


def smooth(img):
    return cv.GaussianBlur(cv.resize(img, None, fx=.5, fy=.5, interpolation=cv.INTER_AREA), (3, 3), .65)


def differ(a, b):
    """The pixels that no neighbour in the other picture explains, and where most of them are."""
    if a.shape != b.shape:
        return 10 ** 6, 'size'
    a, b = smooth(a), smooth(b)
    one = lambda x, y: cv.max(cv.subtract(x, cv.dilate(y, None)), cv.subtract(cv.erode(y, None), x))
    mask = np.uint8(cv.max(one(a, b), one(b, a)).max(axis=2) > 18)
    _, _, stats, _ = cv.connectedComponentsWithStats(cv.dilate(mask, np.ones((7, 10), np.uint8)))
    regions = sorted(((int(mask[y:y + h, x:x + w].sum()) * 4, x * 2, y * 2, w * 2, h * 2) for x, y, w, h, _ in stats[1:]), reverse=True)
    regions = [r for r in regions if r[0] >= 72]
    return sum(r[0] for r in regions), '%d,%d %dx%d' % regions[0][1:] if regions else ''


def lines(work, engine):
    """The lines of each plugin, by its step."""
    all, at, step = collections.defaultdict(lambda: collections.defaultdict(collections.Counter)), None, None
    for log in sorted((work / engine).glob('batch*/log'), key=lambda f: f.stat().st_mtime):
        at = None
        for raw in log.read_text(errors='replace').splitlines():
            s = re.sub(r'\x1b\[[0-9;]*m', '', raw).strip()
            if s.startswith('@@ '):
                at, step = (s[3:].split(' ', 1) + [''])[:2]
                # The last run of it counts.
                if step == 'enable':
                    all.pop(at, None)
                continue
            if at is None or (s := plain(raw)) is None:
                continue
            s = re.sub(r'\d+(\.\d+)? ?ms\b', '<ms>', s)
            all[at][step.split()[0] if step else ''][s] += 1
    return all


def one(work, plugin, logs):
    id = plugin['id']
    results = []
    for e in ('qt', 'ours'):
        f = work / e / id / 'result.json'
        results.append(json.loads(f.read_text()) if f.exists() else {'fault': 'never ran'})
    q, o = results
    row = dict(id=id, entry=plugin['entry'], qt=load(q), ours=load(o), notes=[], pictures={}, only_ours=[], only_qt=[])
    for k in ('popout', 'popout shown', 'reload', 'disable', 'left'):
        if q.get(k) != o.get(k) and 'fault' not in q and 'fault' not in o:
            row['notes'].append(f'{k}: {short(q.get(k))} / {short(o.get(k))}')
    for k in ('bar', 'bar again'):
        a, b = q.get(k), o.get(k)
        if a != b and (not a or not b or a[2] != b[2] or abs(a[0] - b[0]) > 2 or abs(a[1] - b[1]) > 2):
            row['notes'].append(f'{k}: {short(a)} / {short(b)}')
    if load(q) != 'loads' and load(o) != 'loads':
        a, b = [(r.get('enabled') or {}).get('error') for r in results]
        if a != b:
            row['notes'].append(f'error: {short(a)} / {short(b)}')
    qt, ours = (set().union(*logs[e].get(id, {}).values()) for e in ('qt', 'ours'))
    row['only_qt'] = sorted(qt - ours)
    row['only_ours'] = sorted(ours - qt)
    names = {p.stem for e in ('qt', 'ours') for p in (work / e / id).glob('*.png')}
    for n in sorted(names):
        two = [cv.imread(str(work / e / id / f'{n}.png')) for e in ('qt', 'ours')]
        row['pictures'][n] = [-1, 'missing'] if any(t is None for t in two) else list(differ(*two))
    return row


def short(x):
    return json.dumps(x)[:300]


def load(r):
    if 'enabled' not in r:
        return 'fault: ' + r.get('fault', '?')[:80]
    if r.get('fault'):
        return 'fault: ' + r['fault'][:80]
    return 'loads' if r['enabled'].get('loaded') else 'refused'


def main():
    p = argparse.ArgumentParser()
    p.add_argument('work', type=Path)
    p.add_argument('--least', type=int, default=400, help='pixels that make a picture differ')
    a = p.parse_args()
    plugins = json.loads((a.work / 'plugins.json').read_text())
    logs = {e: lines(a.work, e) for e in ('qt', 'ours')}
    with cf.ThreadPoolExecutor(8) as pool:
        rows = list(pool.map(lambda q: one(a.work, q, logs), plugins))
    (a.work / 'compared.json').write_text(json.dumps(rows, indent=1))
    ran = [r for r in rows if 'never ran' not in r['qt'] + r['ours']]
    print(len(plugins), 'plugins,', len(ran), 'ran on both')
    print('loading, Qt / ours:', dict(collections.Counter((r['qt'][:7], r['ours'][:7]) for r in ran)))
    pictures = [(v[0], r['id'], n, v[1]) for r in ran for n, v in r['pictures'].items()]
    print(f'pictures: {len(pictures)}, same: {sum(0 <= v[0] < a.least for v in pictures)}, missing: {sum(v[0] < 0 for v in pictures)}')
    by = collections.Counter(n for v, _, n, _ in pictures if v >= a.least or v < 0)
    print('differing by surface:', dict(by), 'of', dict(collections.Counter(n for _, _, n, _ in pictures)))
    print('behave otherwise:', sum(bool(r['notes']) for r in ran))
    for key, title in (('only_ours', 'lines only ours prints'), ('only_qt', 'lines only Qt prints')):
        c, who = collections.Counter(), collections.defaultdict(list)
        for r in ran:
            for s in {re.sub(r'file://\S*/plugins/[\w.-]+/', '<plugin>/', x) for x in r[key]}:
                c[s] += 1
                who[s].append(r['id'])
        print(f'== {title}: {len(c)} in {sum(bool(r[key]) for r in ran)} plugins')
        for s, n in c.most_common(400):
            print(n, s[:230], '|', ' '.join(who[s][:3]))
    print('== notes')
    for r in ran:
        if r['notes'] or r['qt'] != r['ours']:
            print(r['id'], '|', r['qt'], '|', r['ours'], '|', ' ; '.join(r['notes'])[:400])
    print('== pictures')
    for v, id, n, where in sorted(pictures, reverse=True):
        if v >= a.least or v < 0:
            print(v, id, n, where)


if __name__ == "__main__":
    main()
