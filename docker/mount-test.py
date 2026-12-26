"""Run on Docker Desktop after building tgtdock:api-test-mounts (docs/validation.md)."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile


def run_matrix():
    docker = ['docker', '--context', 'desktop-linux']
    image = subprocess.check_output(docker + ['image', 'inspect', 'tgtdock:api-test-mounts',
                                             '--format', '{{.Id}}'], text=True).strip()
    label = 'tgtdock.mount-test=' + secrets.token_hex(12)
    credentials = json.dumps([secrets.token_hex(12), secrets.token_hex(8)]).encode()
    with ExitStack() as cleanup:
        def volume():
            # Docker assigns fresh names. Never accept caller-supplied volume paths.
            name = subprocess.check_output(docker + ['volume', 'create', '--label', label], text=True).strip()
            cleanup.callback(subprocess.run, docker + ['volume', 'rm', name], check=True)
            return name

        config, primary, extra, blank = (volume() for _ in range(4))
        for case in ('initial', 'missing', 'replaced', 'db-missing', 'db-corrupt',
                     'primary-missing', 'primary-ro', 'extra-ro', 'restored'):
            args = ['run', '--rm', '-i', '--network=none', '--cap-drop=ALL', '--label', label]
            if case.startswith('db-'):
                args += ['--tmpfs', '/config:uid=99,gid=100']
            else:
                args += ['-v', config + ':/config']
            if case != 'primary-missing':
                args += ['-v', primary + ':/disks' + (':ro' if case == 'primary-ro' else '')]
            if case != 'missing':
                secondary = blank if case == 'replaced' else extra
                args += ['-v', secondary + ':/disks/extra' + (':ro' if case == 'extra-ro' else '')]
            subprocess.run(docker + args + ['--entrypoint', 'python3', image, '-u', '/mount-test.py', case],
                           input=credentials, check=True)


def check_refusal(case, reason):
    def images():
        return {p: (p.stat().st_ino, p.stat().st_size, p.stat().st_mtime_ns)
                for p in Path('/disks').rglob('*.raw')}

    before = images()
    assert len(before) == (1 if case == 'primary-missing' else 2)
    db = Path('/config/.tgtdock/state.sqlite')
    if case == 'db-corrupt':
        db.parent.mkdir(mode=0o700)
        db.write_bytes(b'not a SQLite database' * 256)
    if case == 'db-missing':
        assert not db.exists()
    env = dict(os.environ, WEB_IP='127.0.0.1', ISCSI_IP='127.0.0.1', SETUP_CODE=secrets.token_hex(12))
    result = subprocess.run(['sh', '/app/start.sh'], env=env, capture_output=True, timeout=10)
    assert result.returncode > 0 and reason in result.stderr, case
    assert images() == before
    if case == 'db-missing':
        assert not db.exists()
    if case == 'db-corrupt':
        assert db.read_bytes() == b'not a SQLite database' * 256
    if case == 'primary-missing':
        assert not Path('/disks/.tgtdock').exists()
    print('Startup refused; images unchanged:', case)


def check(case):
    import test_support as t
    t.password, t.secret = json.load(sys.stdin)
    initial = case == 'initial'
    blocked = {'missing': 'extra', 'replaced': 'extra', 'extra-ro': 'extra',
               'primary-ro': 'default'}.get(case)
    extra = Path('/disks/extra')
    mounts = {line.split()[4]: line.split()[5].split(',')
              for line in Path('/proc/self/mountinfo').read_text().splitlines()}
    assert '/config' in mounts and ('/disks' in mounts) == (case != 'primary-missing')
    assert (str(extra) in mounts) == (case != 'missing')
    if case.endswith('-ro'):
        assert 'ro' in mounts['/disks' if case == 'primary-ro' else str(extra)]
    refusals = {'db-missing': b'Existing storage without configuration',
                'db-corrupt': b'file is not a database',
                'primary-missing': b'Map /config and /disks as separate mounts'}
    if case in refusals:
        return check_refusal(case, refusals[case])
    server = t.start(initial)
    t.api('login', password=t.password, code=t.code if initial else None)
    params = dict(gib=1, ip='127.0.0.1', client=t.client, secret=t.secret)
    if initial:
        for location in ('default', 'extra'):
            t.change('create', name=location, location=location, **params)
        for disk in t.api('dashboard')['disks']:
            t.change('publish', id=disk['id'])
    dashboard = t.api('dashboard')
    assert dashboard['ready'] and len(dashboard['disks']) == 2
    rows = {d['location']: d for d in dashboard['disks']}
    locations = {loc['id']: loc for loc in dashboard['locations']}
    if initial and Path('/disks').stat().st_dev == extra.stat().st_dev:
        assert all(not l['independent'] and l['reserve']['state']=='unsupported' for l in locations.values())
        t.change('reserve',409,location='default',release=False)
        t.change('create',409,name='Shared',location='default',locations=['default','extra'],
                 part_gib=1,overcommit=True,**params)
    expected = []
    for name in ('default', 'extra'):
        assert locations[name]['read_only'] == (case.endswith('-ro') and name == blocked)
        if name == blocked:
            assert rows[name]['state'] == 'unavailable' and locations[name]['free'] is None
        else:
            assert rows[name]['state'] == 'published'
            expected.append(rows[name]['target'])
    assert sorted(t.targets(server)) == sorted(expected)
    inventory = t.api('scan')
    assert inventory['unavailable'] == ([blocked] if blocked else [])
    assert not inventory['rows']

    baseline = Path('/config/mount-test.json')
    identities = {k: d['target'] for k, d in rows.items()}
    if initial:
        baseline.write_text(json.dumps(identities))
    assert identities == json.loads(baseline.read_text())
    if blocked:
        t.change('create', 409, name='Fallback', location=blocked, **params)
        t.change('publish', 409, id=rows[blocked]['id'])
        t.change('delete', 409, id=rows[blocked]['id'], confirm=blocked)
    missing = case in ('missing', 'replaced')
    if missing:
        assert not extra.exists() or not any(extra.iterdir())
    assert len(list(Path('/disks').rglob('*.raw'))) == (1 if missing else 2)

    with tempfile.NamedTemporaryFile() as key:
        key.write(t.secret.encode())
        key.flush()

        def io(location, *ops):
            base, opts = t.iscsi(rows[location], key.name)
            args = [flag for op in ops for flag in ('-c', op)]
            subprocess.run(base + args + [opts], check=True, timeout=15)

        if initial:
            io('default', 'write -P 0x11 0 4k', 'flush')
            io('extra', 'write -P 0x55 0 4k', 'flush')
        if blocked != 'extra':
            io('extra', 'read -P 0x55 0 4k')
        if blocked != 'default':
            io('default', 'read -P 0x11 0 4k')
        if case == 'extra-ro':
            io('default', 'write -P 0x44 12k 4k', 'flush')
        if case == 'primary-ro':
            io('extra', 'write -P 0x66 4k 4k', 'flush')
        if case == 'missing':
            io('default', 'write -P 0x22 4k 4k', 'flush')
        if case == 'replaced':
            io('default', 'read -P 0x22 4k 4k', 'write -P 0x33 8k 4k', 'flush')
        if case == 'restored':
            io('default', 'read -P 0x22 4k 4k', 'read -P 0x33 8k 4k', 'read -P 0x44 12k 4k')
            io('extra', 'read -P 0x66 4k 4k')
    t.stop(server)
    print('PASS: storage mapping', case)


if __name__ == '__main__':
    if len(sys.argv) == 1:
        run_matrix()
    else:
        check(sys.argv[1])
