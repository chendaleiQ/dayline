"""Poll public metadata. Push only a build signal to the Dayline automation branch."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE if (HERE / 'release_feed.py').is_file() else HERE.parent / 'scripts'))
from release_feed import REPOS, release

REMOTE = 'ssh://git@ssh.github.com:443/chendaleiQ/dayline.git'
BRANCH = 'refs/heads/automation/upstream'


def inspect(key):
    tag, row = release(REPOS[key] + '/releases')
    # Catch late uploads to a release that previously lacked assets.
    parts = sorted((item['name'], item.get('id'), item.get('size'), item.get('digest'),
                    item.get('updated_at')) for item in row['assets']
                    if key != 'kerosene' or item['name'] == f'Kerosene-{tag[1:]}-larp.zip')
    contents = [tag, row.get('id'), row.get('target_commitish'), parts]
    digest = hashlib.sha256(json.dumps(contents, ensure_ascii=True).encode()).hexdigest()
    return {'tag': tag, 'digest': digest}


def dispatch():
    # The credential is a deploy key for this repository only. Never check out
    # or run repository code on the server, and never force-push or update main.
    key = Path(os.environ['CREDENTIALS_DIRECTORY']) / 'dayline-git'
    env = dict(os.environ, GIT_SSH_COMMAND=shlex.join([
        '/usr/bin/ssh', '-F', '/dev/null', '-i', str(key), '-o', 'BatchMode=yes',
        '-o', 'IdentitiesOnly=yes', '-o', 'StrictHostKeyChecking=yes',
        '-o', 'UserKnownHostsFile=' + str(HERE / 'known_hosts'), '-o', 'ConnectTimeout=12']),
        GIT_CONFIG_NOSYSTEM='1', GIT_TERMINAL_PROMPT='0',
        GIT_AUTHOR_NAME='Dayline', GIT_AUTHOR_EMAIL='dayline@localhost',
        GIT_COMMITTER_NAME='Dayline', GIT_COMMITTER_EMAIL='dayline@localhost')
    with tempfile.TemporaryDirectory() as directory:
        def git(*args):
            return subprocess.check_output(['/usr/bin/git', *args], cwd=directory, env=env,
                                           timeout=80, text=True).strip()

        git('init', '-q', '--bare')
        # The new signal uses an existing tree. No source blobs need to
        # traverse the server link, even as more engines and fonts are added.
        git('fetch', '-q', '--no-tags', '--depth=1', '--filter=blob:none', REMOTE,
            'refs/heads/main:refs/heads/main', 'refs/heads/automation/*:refs/heads/automation/*')
        base = git('rev-parse', 'refs/heads/main')
        previous = git('for-each-ref', '--format=%(objectname)', BRANCH)
        parents = ['-p', previous] if previous and previous != base else []
        commit = git('commit-tree', base + '^{tree}', *parents, '-p', base, '-m', 'ci: 检查 Dayline 上游版本')
        git('push', '--quiet', REMOTE, commit + ':' + BRANCH)
        return commit


def run(state, today):
    old = json.loads(state.read_text()) if state.is_file() else {}
    current = {k: v for k, v in old.get('releases', {}).items() if k in REPOS}
    failed = []
    with ThreadPoolExecutor(max_workers=len(REPOS)) as pool:
        requests = {k: pool.submit(inspect, k) for k in REPOS}
        for key, future in requests.items():
            try:
                current[key] = future.result()
                print(key, current[key]['tag'])
            except Exception as exc:
                failed.append(key)
                print(key, type(exc).__name__, str(exc)[:160], file=sys.stderr)
    changed = sorted(k for k, value in current.items() if value != old.get('releases', {}).get(k))
    # A signal sent with an unavailable feed can fail the all-source CI check.
    # Retry once on recovery even when the missing feed has not changed.
    recovered = not failed and old.get('partial')
    if current and (changed or recovered or (not failed and old.get('date') != today)):
        print('Checking', ', '.join(changed) or ('feeds recovered' if recovered else 'daily integrity'))
        commit = dispatch()
        print('Dispatched', commit)
        # Unsuccessful dispatches must be retried on the next timer tick.
        tmp = state.with_suffix('.tmp')
        tmp.write_text(json.dumps(dict(releases=current, date=today, commit=commit, partial=bool(failed)), indent=2) + '\n')
        tmp.replace(state)
    else:
        print('No new release signal')
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(run(Path(os.environ['STATE_DIRECTORY']) / 'last.json',
                 datetime.now(timezone.utc).date().isoformat()))
