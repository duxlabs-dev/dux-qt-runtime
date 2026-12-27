"""Fetches every plugin of the registry as plain files: no hooks, submodules, LFS, credentials or build steps."""
import argparse, concurrent.futures as cf, hashlib, json, os, re, shutil, subprocess as sp
from pathlib import Path

ENV = {'PATH': '/usr/bin:/bin', 'HOME': '/nonexistent', 'GIT_TERMINAL_PROMPT': '0', 'GIT_LFS_SKIP_SMUDGE': '1',
       'GIT_CONFIG_NOSYSTEM': '1', 'GIT_CONFIG_GLOBAL': '/dev/null', 'GIT_ASKPASS': '/bin/false', 'GIT_ALLOW_PROTOCOL': 'https'}


def folder(repo):
    name = re.sub(r'[^A-Za-z0-9_.-]', '_', repo.rstrip('/').removesuffix('.git').split('/')[-1])
    return f"{name}-{hashlib.sha256(repo.encode()).hexdigest()[:8]}"


def clone(repo, to):
    if (to / '.git').exists():
        return ''
    if not re.match(r'https://[\w.-]+/', repo):
        return 'not https: ' + repo
    cmd = ['git', '-c', 'core.hooksPath=/dev/null', '-c', 'core.fsmonitor=false', '-c', 'http.lowSpeedLimit=2000',
           '-c', 'http.lowSpeedTime=20', 'clone', '-q', '--depth', '1', '--single-branch', '--no-tags', '--', repo, str(to)]
    try:
        r = sp.run(cmd, env=ENV, capture_output=True, text=True, timeout=240, stdin=sp.DEVNULL)
        fault = r.stderr.strip().splitlines()[-1] if r.returncode else ''
    except sp.TimeoutExpired:
        fault = 'timed out'
    if fault:
        shutil.rmtree(to, ignore_errors=True)
    return fault


def main():
    p = argparse.ArgumentParser()
    p.add_argument('data', type=Path, help='holds dux-plugin-registry and gets repos/ and index.json')
    a = p.parse_args()
    entries = [json.loads(f.read_text()) | {'entry': f.stem} for f in sorted((a.data / 'dux-plugin-registry/plugins').glob('*.json'))]
    repos = {e['repo']: folder(e['repo']) for e in entries}
    with cf.ThreadPoolExecutor(12) as pool:
        faults = dict(zip(repos, pool.map(lambda r: clone(r, a.data / 'repos' / repos[r]), repos)))
    index = []
    for e in entries:
        base = a.data / 'repos' / repos[e['repo']]
        at = (base / (e.get('path') or '.')).resolve()
        found = at / 'plugin.json'
        fault = faults[e['repo']]
        if not fault and (not at.is_relative_to(base.resolve()) or not found.is_file()):
            fault = 'no plugin.json at its path'
        index.append({'entry': e['entry'], 'id': e['id'], 'repo': e['repo'], 'dir': None if fault else str(at.relative_to(a.data.resolve())), 'fault': fault})
    (a.data / 'index.json').write_text(json.dumps(index, indent=1))
    print(len(index), 'entries,', len(repos), 'repositories,', sum(not i['fault'] for i in index), 'usable')
    for i in index:
        if i['fault']:
            print(i['entry'], '-', i['fault'][:150])


main()
