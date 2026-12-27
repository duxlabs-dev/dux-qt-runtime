"""Writes for each plugin whether it works as on Qt, as a Markdown table. See README.md. Needs OpenCV for the pictures.

    report.py WORK [--rounds DIR…] > plugins.md

What differs between two runs of Qt itself, such as which window got the keyboard, is no difference: with --rounds, more
runs of those that differed, a picture counts as the same if one run of ours has one that a run of Qt had, and a line
counts only if every run of ours has it and none of Qt.
"""
import argparse, collections, json
from pathlib import Path

import compare as c

SAY = {'after': 'shell', 'again': 'bar after a reload', 'controls': 'control centre', 'card': 'dash card', 'dash': 'dash tab',
       'bar': 'bar widget', 'settings': 'settings page', 'desktop': 'desktop widget'}


def results(work, engine, id):
    f = work / engine / id / 'result.json'
    return json.loads(f.read_text()) if f.exists() else None


def reason(r):
    e = (r.get('enabled') or {}).get('error') or {}
    text = e.get('detail') or e.get('title') or '' if isinstance(e, dict) else str(e)
    lines = [l.strip() for l in str(text).splitlines() if l.strip()]
    return lines[-1].split('/plugins/')[-1][:160] if lines else '?'


def one(works, plugin, logs):
    id = plugin['id']
    runs = {e: [w for w in works if results(w, e, id)] for e in ('qt', 'ours')}
    if not runs['qt'] or not runs['ours']:
        return 'not run', ''
    last = {e: results(runs[e][-1], e, id) for e in runs}
    q, o = c.load(last['qt']), c.load(last['ours'])
    if q == 'refused' and o == 'refused':
        return 'as on Qt', f'refused by both: {reason(last["qt"])}'
    if q != o:
        return 'no', f'{o}: {reason(last["ours"])}'
    differ = []
    for k, say in (('popout', 'popout'), ('reload', 'reloading'), ('disable', 'disabling'), ('left', 'what is left')):
        if not any(results(a, 'qt', id).get(k) == results(b, 'ours', id).get(k) for a in runs['qt'] for b in runs['ours']):
            differ.append(say)
    names = {p.stem for e in runs for w in runs[e] for p in (w / e / id).glob('*.png')}
    for n in sorted(names):
        best = None
        for a in runs['qt']:
            for b in runs['ours']:
                two = [c.cv.imread(str(w / e / id / f'{n}.png')) if (w / e / id / f'{n}.png').exists() else None for w, e in ((a, 'qt'), (b, 'ours'))]
                if two[0] is None or two[1] is None:
                    v = (0 if two[0] is two[1] else 10 ** 7, '')
                else:
                    v = c.differ(*two)
                best = min(best or v, v)
        if best[0] >= 400:
            differ.append(f'{SAY.get(n, n)} looks otherwise ({"missing" if best[0] == 10 ** 7 else str(best[0]) + " pixels"})')
    said = {e: [{s for step in logs[w, e].get(id, {}).values() for s in step} for w in runs[e]] for e in runs}
    extra = set.intersection(*said['ours']) - set.union(*said['qt'])
    lines = [s.split('/plugins/')[-1].split('/', 1)[-1][:150] for s in sorted(extra)]
    if differ:
        return 'mostly', '; '.join(differ + [f'also says: {l}' for l in lines[:2]])
    if lines:
        return 'as on Qt', 'but prints otherwise: ' + '; '.join(lines[:2])
    return 'as on Qt', ''


def main():
    p = argparse.ArgumentParser()
    p.add_argument('work', type=Path)
    p.add_argument('--rounds', type=Path, nargs='*', default=[])
    a = p.parse_args()
    works = [a.work, *a.rounds]
    plugins = json.loads((a.work / 'plugins.json').read_text())
    logs = {(w, e): c.lines(w, e) for w in works for e in ('qt', 'ours')}
    with c.cf.ThreadPoolExecutor(8) as pool:
        rows = list(pool.map(lambda q: (q, *one(works, q, logs)), plugins))
    count = collections.Counter(r[1] for r in rows)
    print('# Plugins of the registry on our runtime\n')
    print(', '.join(f'{n} {k}' for k, n in count.most_common()) + f', of {len(rows)}.\n')
    print('| Plugin | Entry | Works | |\n|---|---|---|---|')
    order = {'no': 0, 'mostly': 1, 'not run': 2, 'as on Qt': 3}
    for q, verdict, why in sorted(rows, key=lambda r: (order[r[1]], not r[2], r[0]['id'].lower())):
        print(f"| {q['id']} | {q['entry']} | {verdict} | {why.replace('|', '/')} |")


main()
