"""Only in an isolated api-test root with fresh tmpfs /config and disposable Btrfs /disks."""
import fcntl
import os
from pathlib import Path
import secrets
import signal
import subprocess
import time
from test_support import api, change, client, code, iscsi, password, start, stop, targets

mounts = Path('/proc/self/mountinfo').read_text().splitlines()
for path, kind in [('/config', 'tmpfs'), ('/disks', 'btrfs')]:
    assert any(line.split()[4] == path and f' - {kind} ' in line for line in mounts)
    assert not any(Path(path).iterdir())
assert {line.split(':')[0].strip() for line in Path('/proc/net/dev').read_text().splitlines()[2:]} == {'lo'}

server = start(True)
api('login', password=password, code=code)
clients = []
for i in range(1, 4):
    key = Path(f'/config/key-{i}')
    key.write_text(secrets.token_hex(8))
    change('create', name=f'Disk{i}', location='default', gib=1, ip='127.0.0.1',
           client=client, secret=key.read_text(), overcommit=True)
    change('publish', id=i)
    row = api('dashboard')['disks'][i-1]
    base, opts = iscsi(row, key)
    clients.append((base, opts))
    subprocess.run(base + ['-c', 'write -P 0x5a 0 256k', '-c', 'flush', opts], check=True, timeout=15)
change('unpublish', id=3)
original = targets(server)
assert len(original) == 2


def wait_for(check):
    for _ in range(200):
        dashboard = api('dashboard')
        if check(dashboard):
            return dashboard
        time.sleep(.05)
    raise AssertionError('Timed out waiting for maintenance or session state')


base, opts = clients[0]
with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as pc:
    try:
        wait_for(lambda data: data['disks'][0]['connected'])
        for apply in (False, True):
            api('optimize', apply=apply)
            data = wait_for(lambda d: d['optimization']['state'] != 'running')
            job = data['optimization']
            assert job['state'] == 'done' and job['ids'] == [2, 3] and job['skipped'] == 1, job
            assert job['matched'] == 7 * 65536, job
            assert [d['state'] for d in data['disks']] == ['connected', 'published', 'offline']
            assert sorted(targets(server)) == sorted(original)
            print('PASS: connected skipped, waiting kept published, offline preserved', job, flush=True)
    finally:
        output, _ = pc.communicate(b'read -P 0x5a 0 256k\nquit\n', timeout=10)
    assert pc.returncode == 0 and b'read 262144/262144' in output, output

base, opts = clients[1]
subprocess.run(base + ['-c', 'write -P 0x11 0 64k', '-c', 'read -P 0x5a 64k 192k', opts], check=True, timeout=15)
change('publish', id=3)
base, opts = clients[2]
subprocess.run(base + ['-c', 'read -P 0x5a 0 256k', opts], check=True, timeout=15)
print('PASS: independent writes after reopening both disks')


def optimize():
    before = [d['state'] for d in api('dashboard')['disks']]
    assert all(state in ('offline', 'published') for state in before)
    api('optimize', apply=True)
    data = wait_for(lambda d: d['optimization']['state'] != 'running')
    job = data['optimization']
    assert job['state'] == 'done' and not job['cache_failed'], job
    assert [d['state'] for d in data['disks']] == before, data['disks']
    return job


def io(*commands):
    base, opts = clients[1]
    args = [arg for command in commands for arg in ('-c', command)]
    subprocess.run(base + args + [opts], check=True, timeout=15)


# Changed eligibility must compare the previously skipped disk with the other two.
first = optimize()
assert first['reused'] == 2 and first['scanned'] == 5 * 65536, first
assert len(list(Path('/config/.tgtdock').glob('blocks-v2-*'))) == 3
clean = optimize()
assert clean['reused'] == 3 and clean['scanned'] == 0, clean
io('write -P 0x5a 0 64k', 'flush')
change('unpublish', id=2)
change('publish', id=2)
io('discard 64k 64k', 'write -P 0x77 512k 64k', 'flush')
stop(server)
server = start()
api('login', password=password)
# Read-only analysis must not consume change tracking, even across target teardown.
api('optimize', apply=False)
analysis = wait_for(lambda d: d['optimization']['state'] != 'running')['optimization']
assert analysis['state'] == 'done' and analysis['scanned'] == 12 * 65536, analysis
updated = optimize()
assert (updated['reused'], updated['scanned'], updated['matched']) == (3, 2 * 65536, 65536), updated
io('read -P 0x5a 0 64k', 'read -P 0 64k 64k', 'read -P 0x77 512k 64k')
assert optimize()['scanned'] == 0
print('PASS: incremental after restart, write, UNMAP, new data and analysis', updated, flush=True)
# A partial write across a block boundary must invalidate both complete blocks.
io('write -P 0x44 196096 1024', 'flush')
boundary = optimize()
assert boundary['reused'] == 3 and boundary['scanned'] == 2 * 65536, boundary
io('write -P 0x55 0 64k', 'flush')
change('unpublish', id=2)
bitmap, = Path('/config/.tgtdock').glob('dirty-*')
bitmap.write_bytes(b'incomplete')
recovered = optimize()
assert recovered['reused'] == 2 and recovered['scanned'] == 4 * 65536, recovered
change('publish', id=2)
io('read -P 0x55 0 64k')
print('PASS: boundary write and single-disk rebuild after lost change tracking')


def login_during_scan(apply):
    # Freeze only the scanner process so even a fast machine can exercise the handoff.
    row = api('dashboard')['disks'][1]
    base, opts = clients[1]
    api('optimize', apply=apply)
    server.send_signal(signal.SIGSTOP)
    pc = None
    try:
        assert os.WIFSTOPPED(os.waitpid(server.pid, os.WUNTRACED)[1])
        gates = [p for p in Path(f'/proc/{server.pid}/fd').iterdir()
                 if os.readlink(p).startswith('/tmp/tgtdock/gate-')]
        assert len(gates) == 2, 'scan finished before login test'
        with gates[0].open('rb') as gate:
            assert os.fstat(gate.fileno()).st_size == 4
            found = subprocess.check_output(['iscsi-ls', '-i', client, 'iscsi://127.0.0.1'], timeout=5)
            assert row['target'].encode() in found
            args = ['iscsi-readcapacity16', '-i', client, 'iscsi://127.0.0.1/'+row['target']+'/1']
            env = dict(os.environ, LIBISCSI_CHAP_USERNAME=row['user'], LIBISCSI_CHAP_PASSWORD=secrets.token_hex(8))
            assert subprocess.run(args, env=env, capture_output=True, timeout=5).returncode != 0
            assert subprocess.run(base + ['-c', 'length', opts.replace(client, client+'-wrong')],
                                  capture_output=True, timeout=5).returncode != 0
            assert os.fstat(gate.fileno()).st_size == 4, 'discovery or failed login stopped scan'
            pc = subprocess.Popen(base + ['-c', 'write -P 0x31 384k 64k', '-c', 'flush',
                                          '-c', 'read -P 0x55 0 64k', opts], stdout=subprocess.PIPE)
            for _ in range(200):
                if not os.fstat(gate.fileno()).st_size:
                    break
                time.sleep(.01)
            else:
                raise AssertionError('authenticated login did not signal maintenance')
            try:
                fcntl.flock(gate, fcntl.LOCK_SH | fcntl.LOCK_NB)
                raise AssertionError('scanner released its lock too early')
            except BlockingIOError:
                pass
            try:
                pc.wait(timeout=.15)
                raise AssertionError('client completed I/O before handoff')
            except subprocess.TimeoutExpired:
                pass
    finally:
        server.send_signal(signal.SIGCONT)
        if pc:
            output, _ = pc.communicate(timeout=10)
    assert pc.returncode == 0 and b'wrote 65536/65536' in output, output
    job = wait_for(lambda d: d['optimization']['state'] != 'running')['optimization']
    assert job['state'] == 'preempted' and job['ids'] == [1, 2, 3], job
    assert not job['cache_failed'], job
    io('read -P 0x31 384k 64k', 'read -P 0x77 512k 64k')
    print('PASS: discovery, denied logins, authenticated handoff and data, apply =', apply, flush=True)


io('write -P 0x63 1M 64M', 'flush')
login_during_scan(False)
login_during_scan(True)
io('discard 1M 64M', 'flush')
optimize()
io('write -P 0x26 384k 64k', 'flush')
assert optimize()['scanned'] == 65536
io('read -P 0x26 384k 64k', 'read -P 0x55 0 64k')
print('PASS: incremental tracking after login priority')

# A new match must be found when a previously connected disk rejoins, even
# though neither disk has changed since its own most recent optimization.
base, opts = clients[0]
subprocess.run(base + ['-c', 'write -P 0x82 768k 64k', '-c', 'flush', opts], check=True, timeout=15)
assert optimize()['scanned'] == 65536
with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as pc:
    try:
        wait_for(lambda d: d['disks'][0]['connected'])
        io('write -P 0x82 384k 64k', 'flush')
        api('optimize', apply=True)
        subset = wait_for(lambda d: d['optimization']['state'] != 'running')['optimization']
        assert subset['ids'] == [2, 3] and subset['reused'] == 2 and subset['scanned'] == 65536, subset
    finally:
        pc.communicate(b'quit\n', timeout=10)
wait_for(lambda d: not d['disks'][0]['connected'])
joined = optimize()
assert joined['reused'] == 3 and not joined['scanned'] and joined['matched'] >= 65536, joined
assert not optimize()['matched']
print('PASS: clean disks optimized apart compared on reunion', flush=True)

# Persist idle mode. A real timer and a short session exercise the TGT revision,
# not a special application clock or a test-only scheduler endpoint.
api('schedule', daily='', idle_minutes=1, timezone='Asia/Seoul')
stop(server)
server = start()
api('login', password=password)
assert api('dashboard')['optimization']['idle_minutes'] == 1
io('write -P 0x27 384k 64k', 'flush')
started = time.monotonic()
while time.monotonic() - started < 90:
    job = api('dashboard')['optimization']
    if job['state']:
        assert time.monotonic() - started >= 59, job
        if job['state'] != 'running':
            break
    time.sleep(1)
assert job['state'] == 'done' and job['reused'] == 3 and job['scanned'] == 65536, job
io('read -P 0x27 384k 64k')
api('optimize', apply=False)
wait_for(lambda d: d['optimization']['state'] != 'running')
# A read-only reconnect must not launch a zero-work optimizer or replace this report.
time.sleep(82)
job = api('dashboard')['optimization']
assert job['state'] == 'done' and not job['apply'], job
api('schedule', daily='', idle_minutes=0)
stop(server)
print('PASS: persisted idle interval, changed block and no-op read-only reconnect')
