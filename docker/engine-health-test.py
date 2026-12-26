"""Private namespace only. Signal only the direct tgtd child of this disposable service."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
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
os.environ['LD_PRELOAD'] = '/boundary-fault.so'
assert Path('/boundary-fault.so').is_file()
health = Path('/tmp/tgtdock/health')


def healthy():
    r = subprocess.run(['/app/tgtdock', '--health'], capture_output=True, timeout=2)
    assert not r.stdout and not r.stderr and r.returncode in (0, 1)
    return r.returncode == 0


def wait(check, timeout=9):
    until = time.monotonic()+timeout
    while time.monotonic() < until:
        if check():
            return
        time.sleep(.05)
    raise AssertionError('condition timed out')


def children():
    result = []
    for path in Path(f'/proc/{server.pid}/task').glob('*/children'):
        try:
            for pid in path.read_text().split():
                if os.readlink(f'/proc/{pid}/exe') == '/usr/local/sbin/tgtd':
                    result.append(int(pid))
        except FileNotFoundError:
            pass
    return result


def child():
    pid, = children()
    return pid


def boot(first=False):
    proc = start(first)
    api('login', password=password, code=code if first else None)
    assert healthy()
    return proc


assert not healthy() and not health.parent.exists()
server = boot(True)
for i in range(2):
    change('create', name=f'Test{i}', location='default', ip='127.0.0.1', client=client,
           secret=secret, gib=2, overcommit=True, **(dict(part_gib=1, locations=['default','extra']) if i else {}))
    change('publish', id=i+1)
raw, split = api('dashboard')['disks']
pattern = os.urandom(4096)
conn = Wire(raw)
conn.io(data=pattern)
conn.io(size=0)
conn.logout()
first = child()
wrong = subprocess.run(['tgtadm', '-m', 'target', '-o', 'show'], capture_output=True, timeout=2,
                       env=dict(os.environ, TGT_IPC_SOCKET='/tmp/tgtdock/control', TGTDOCK_EXPECT_PID=str(server.pid)))
assert wrong.returncode != 0 and not wrong.stdout
os.kill(first, signal.SIGSTOP)
try:
    wait(lambda: not healthy())
    wait(lambda: not health.exists())
    assert api('status')['logged'] and not api('dashboard')['ready'] and children() == [first]
    assert not healthy() and not health.exists()
finally:
    os.kill(first, signal.SIGCONT)
wait(healthy)
assert child() == first
print('PASS: hung control unhealthy without replacement, independent of dashboard access')

inject = Path('/tmp/inject')
with closing(Wire(split)) as conn, ThreadPoolExecutor(1) as pool:
    inject.write_text('p6')
    pending = pool.submit(conn.io, (1<<30)-4096, b'z'*8192)
    wait(Path('/tmp/paused').exists, 3)
    os.kill(first, signal.SIGKILL)
    assert pending.exception(timeout=4) is not None
    inject.unlink()
wait(lambda: not healthy())
wait(healthy, 16)
second = child()
assert first != second and targets(server) == [raw['target']]
a, b = api('dashboard')['disks']
assert a['state'] == 'published' and a['target'] == raw['target']
assert b['phase'] == 'interrupted' and b['state'] != 'published'
assert list(Path('/disks/.tgtdock').glob('.redo-*'))
with closing(sqlite3.connect('file:/config/.tgtdock/state.sqlite?mode=ro', uri=True)) as db:
    assert db.execute('SELECT observed FROM engine_loss').fetchone()[0].endswith('Z')
with closing(Wire(a)) as conn:
    assert conn.io() == pattern
    server.terminate()
    time.sleep(.7)
    assert not healthy() and server.poll() is None and child() == second
    assert conn.io() == pattern
assert server.wait(timeout=10) == 0
print('PASS: one restart, original authenticated RAW access, uncertain live write quarantined, replacement drain')

server = boot()
assert targets(server) == [raw['target']]
change('unpublish', id=2)
change('publish', id=2)
conn = Wire(split)
assert conn.io((1<<30)-4096, size=8192) == b'z'*8192
conn.logout()
held = Wire(raw)
os.kill(child(), signal.SIGKILL)
held.close()
wait(lambda: not healthy())
wait(healthy, 16)
assert targets(server) == [split['target']]  # Active session, even without a redo file.
os.kill(child(), signal.SIGKILL)
wait(lambda: not healthy())
time.sleep(6)
assert not children() and not healthy() and api('status')['logged']
stop(server)
print('PASS: active RAW session not admitted; second crash stays down')

server = boot()
os.kill(child(), signal.SIGKILL)
wait(lambda: not children())
with socket.socket() as busy:
    busy.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    busy.bind(('127.0.0.1', 3260))
    busy.listen()
    time.sleep(6)
    assert not healthy() and not children()
assert not healthy()
stop(server)
print('PASS: occupied portal stops automatic recovery')

server = boot()
os.kill(child(), signal.SIGKILL)
wait(lambda: not health.exists())
stop(server)
assert not healthy()
print('PASS: intentional shutdown during recovery delay cancels restart')
