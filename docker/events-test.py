"""Fault injection only on a fresh, capped, loopback-only api-test instance."""
from contextlib import closing
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
from test_support import api, change, client, code, iscsi, password, secret, start, stop

mounts = Path('/proc/self/mountinfo').read_text().splitlines()
for path in ['/config', '/disks']:
    assert any(line.split()[4] == path and ' - tmpfs ' in line for line in mounts)
    assert not any(Path(path).iterdir())
assert {line.split(':')[0].strip() for line in Path('/proc/net/dev').read_text().splitlines()[2:]} == {'lo'}
fs = os.statvfs('/disks')
assert fs.f_blocks * fs.f_frsize == 96 * 2**20
log = tempfile.TemporaryFile()
server = start(True, stderr=log)
api('login', password=password, code=code)
key = Path('/config/test-key')
key.write_text(secret)
for disk, options in [(1, {}), (2, dict(part_gib=1, locations=['default']))]:
    change('create', name=f'Test{disk}', gib=2, location='default', ip='127.0.0.1',
           client=client, secret=secret, overcommit=True, **options)
    change('publish', id=disk)
rows = api('dashboard')['disks']


def io(disk, command, fail=False):
    base, opts = iscsi(rows[disk-1], key)
    run = subprocess.run(base + ['-c', command, opts], capture_output=True, timeout=10)
    if fail:
        assert run.returncode and b'write failed' in run.stdout + run.stderr
    else:
        assert run.returncode == 0, command


def events():
    return api('dashboard')['events']


io(2, 'write -P 0x35 0 4k')
with tempfile.TemporaryFile(dir='/disks') as filler:
    fs = os.fstatvfs(filler.fileno())
    os.posix_fallocate(filler.fileno(), 0, fs.f_bavail * fs.f_frsize)
    assert api('dashboard')['locations'][0]['free'] == 0
    io(1, 'write -P 0x83 0 4k', True)
    io(1, 'write -P 0x83 0 4k', True)
    io(2, 'write -P 0x83 1G 4k', True)
    stop(server)
    # Startup must be able to allocate its disposable sparse/reclaim probe.
    filler.truncate(0)
    server = start(stderr=log)
    api('login', password=password)
    view = events()
    assert not view['degraded'], view
    errors = {e['disk']: e for e in view['records'] if e['kind'] == 'write'}
    assert set(errors) == {1, 2} and errors[1]['count'] >= 2, view
    for event in errors.values():
        assert event['location'] == 'default' and event['reason'] == 'space'
        assert datetime.fromisoformat(event['last'].replace('Z', '+00:00')).tzinfo == timezone.utc
    assert {'capacity', 'shutdown', 'logout'} <= {e['kind'] for e in view['records']}, view
    print('PASS: failed RAW and split writes survive immediate restart, with counts and UTC')
    assert all(row['state'] == 'published' for row in api('dashboard')['disks'])
    fs = os.fstatvfs(filler.fileno())
    os.posix_fallocate(filler.fileno(), 0, fs.f_bavail * fs.f_frsize)
    assert api('dashboard')['locations'][0]['free'] == 0
    with closing(sqlite3.connect('file:/config/.tgtdock/events.sqlite?mode=rw', uri=True)) as db:
        db.execute('BEGIN EXCLUSIVE')
        io(1, 'write -P 0x83 0 4k', True)
        io(2, 'read -P 0x35 0 4k')
        for _ in range(40):
            if events()['degraded']:
                break
            time.sleep(.05)
        else:
            raise AssertionError('event storage failure invisible')
        db.rollback()
io(1, 'write -P 0x83 0 4k')
io(1, 'read -P 0x83 0 4k')
for _ in range(40):
    if any(e['kind'] == 'capacity_ok' and e['count'] >= 1 for e in events()['records']):
        break
    time.sleep(.05)
else:
    raise AssertionError('event storage failed to recover')
stop(server)
log.seek(0)
alerts = b'\n'.join(line for line in log if b'event=' in line)
assert b'event=write disk=1 storage=default reason=space' in alerts
for value in [code, password, secret, client, rows[0]['target'], rows[1]['target']]:
    assert value.encode() not in alerts and value not in json.dumps(view)
print('PASS: unavailable history cannot mask failed writes or prevent other reads; recovery and redaction')
