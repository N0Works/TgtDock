"""Run only inside boundary-test with fresh capped tmpfs and loopback."""
from contextlib import closing
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import signal
import socket
import sqlite3
import subprocess
import time
from test_support import Wire, api, change, client, code, password, secret, start, stop, targets

assert socket.if_nameindex() == [(1, 'lo')] and os.getuid() != 0
for root in ['/config', '/disks', '/disks/extra']:
    assert any(line.split()[4] == root and ' - tmpfs ' in line for line in Path('/proc/self/mountinfo').read_text().splitlines())
    assert {p.name for p in Path(root).iterdir()} == ({'extra'} if root == '/disks' else set())
assert Path('/boundary-fault.so').is_file()
os.environ['LD_PRELOAD'] = '/boundary-fault.so'
G = 1 << 30
db = Path('/config/.tgtdock/state.sqlite')
env = dict(os.environ, WEB_IP='127.0.0.1', ISCSI_IP='127.0.0.1')


def sql(statement):
    with closing(sqlite3.connect(f'file:{db}?mode=rw', uri=True)) as connection:
        result = connection.execute(statement).fetchall()
        connection.commit()
        return result


def launch(previous):
    proc = start(previous == 'first')
    api('dashboard', 401)
    api('login', password=password, code=code if previous == 'first' else None)
    view = api('dashboard')
    assert view['previous_stop'] == previous, (previous, view['previous_stop'])
    assert sql('SELECT phase FROM lifecycle') == [('running',)]
    return proc


def kill(proc):
    os.killpg(proc.pid, signal.SIGKILL)
    assert proc.wait(timeout=3) == -signal.SIGKILL


def refused():
    result = subprocess.run(['sh', '/app/start.sh'], env=dict(env, SETUP_CODE=code), capture_output=True, timeout=6)
    assert result.returncode > 0 and not Path('/tmp/tgtdock/control.0').exists()


proc = launch('first')
for i in range(3):
    options = dict(locations=['default', 'extra'], part_gib=1) if i == 1 else {}
    change('create', name=f'Disk{i}', location='default', ip='127.0.0.1', client=client,
           secret=secret, overcommit=True, gib=2, **options)
    if i != 2:
        change('publish', id=i+1)
raw, split, offline = api('dashboard')['disks']
assert split['split']['placement'] == [1, 1]
expected = sorted([raw['target'], split['target']])
marker = os.urandom(4096)
with closing(Wire(raw)) as conn:
    conn.io(data=marker)
    conn.io(size=0)
    assert conn.io() == marker
    proc.terminate()
    time.sleep(.65)
    assert proc.poll() is None and sql('SELECT phase FROM lifecycle') == [('running',)]
assert proc.wait(timeout=15) == 0 and sql('SELECT phase FROM lifecycle') == [('clean',)]
proc = launch('clean')
assert sorted(targets(proc)) == expected
with closing(Wire(raw)) as conn:
    assert conn.io() == marker
    kill(proc)
proc = launch('running')
with closing(Wire(raw)) as conn:
    assert conn.io() == marker
print('PASS: authenticated SCSI flush, active drain, clean and killed service, published intent only')

inject, paused = Path('/tmp/inject'), Path('/tmp/paused')
def wait_pause():
    for _ in range(400):
        if paused.exists():
            paused.unlink()
            return
        time.sleep(.01)
    raise AssertionError('recovery checkpoint not reached')


payload = os.urandom(8192)
with closing(Wire(split)) as conn, ThreadPoolExecutor(1) as pool:
    inject.write_text('p6')
    pending = pool.submit(conn.io, G-4096, payload)
    wait_pause()
    kill(proc)
    assert pending.exception(timeout=4) is not None
redo, = Path('/disks/.tgtdock').glob('.redo-*')
evidence = redo.read_bytes()
assert payload in evidence
inject.write_text('p4')
proc = subprocess.Popen(['sh', '/app/start.sh'], env=env, start_new_session=True)
wait_pause()
assert sql('SELECT phase FROM lifecycle') == [('recovering',)]
kill(proc)
inject.unlink()
assert redo.read_bytes() == evidence
proc = launch('recovering')
assert not redo.exists() and sorted(targets(proc)) == expected
with closing(Wire(split)) as conn:
    assert conn.io(G-4096, size=8192) == payload
stop(proc)
print('PASS: client interrupted mid-boundary and server killed again mid-replay; exact new data')

part, = Path('/disks/extra/.tgtdock').glob('*.part')
saved = part.with_suffix('.saved')
part.rename(saved)
for replacement in (False, True):
    if replacement:
        with part.open('xb') as f:
            f.truncate(G)
    proc = launch('clean')
    assert targets(proc) == [raw['target']] and part.exists() == replacement
    with closing(Wire(raw)) as conn:
        assert conn.io() == marker
    stop(proc)
    if replacement:
        assert part.stat().st_blocks == 0
        part.unlink()
saved.rename(part)
redo.write_bytes(b'corrupt')
proc = launch('clean')
assert targets(proc) == [raw['target']]
change('unpublish', id=split['id'])
change('delete', 409, id=split['id'], confirm=split['name'])
change('grow', 409, id=split['id'], gib=3, overcommit=True)
stop(proc)
assert redo.read_bytes() == b'corrupt'
redo.unlink()
path = Path('/disks/.tgtdock') / (offline['target'].split(':')[-1]+'.raw')
before = path.stat()
sql("UPDATE disks SET data=json_set(data,'$.phase','deleting') WHERE id=3")
proc = launch('review')
assert targets(proc) == [raw['target']] and path.stat().st_ino == before.st_ino
stop(proc)
print('PASS: missing/replaced part, corrupt redo and interrupted deletion isolated, other LUN intact')

sql('DROP TABLE lifecycle')
sql('PRAGMA user_version=0')
proc = launch('legacy')
stop(proc)
original = db.read_bytes()
backup = db.with_suffix('.saved')
db.rename(backup)
refused()
assert not db.exists()
db.symlink_to('/config/no-such-file')
refused()
assert db.is_symlink() and not Path('/config/no-such-file').exists()
db.unlink()
os.link(backup, db)
refused()
db.unlink()
for content in (b'', b'broken' * 1024):
    db.write_bytes(content)
    refused()
    assert db.read_bytes() == content
for mutation in ['DELETE FROM admin', 'DROP TABLE disks', 'DELETE FROM locations', 'DELETE FROM lifecycle',
                 'ALTER TABLE disks DROP COLUMN secret', "UPDATE disks SET secret='' WHERE id=1",
                 "UPDATE disks SET data=json_set(data,'$.grow_to',5) WHERE id=1"]:
    db.write_bytes(original)
    sql(mutation)
    before = db.read_bytes()
    refused()
    assert db.read_bytes() == before
assert backup.read_bytes() == original
print('PASS: missing legacy evidence reported; unsafe DB, schema, enrollment and disk state refused')
