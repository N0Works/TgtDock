"""Run only in the api-test stage, with empty tmpfs mounts and no network."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import fcntl
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import sqlite3
import subprocess
import tempfile
import time
from urllib.error import URLError
from test_support import api, change, client, code, iscsi, password, secret, start, stop, targets

for mount in ['/config', '/disks']:
    assert any(line.split()[4] == mount and ' - tmpfs ' in line for line in Path('/proc/self/mountinfo').read_text().splitlines())
    assert not any(Path(mount).iterdir())


# Test tgtd directly: the manager's later portal check cannot rule out a transient wildcard bind.
with socket.socket() as busy, tempfile.TemporaryDirectory() as work:
    busy.bind(('127.0.0.1', 13260))
    busy.listen(1)
    for args in (['--iscsi', 'portal=127.0.0.1:13260'], ['--iscsi', 'nop_interval=10'], []):
        result = subprocess.run(['tgtd', '-f', *args], timeout=5, capture_output=True,
                                env=dict(os.environ, TGT_IPC_SOCKET=work+'/control'))
        assert result.returncode > 0 and b'No usable iSCSI portal' in result.stderr, result.stderr
print('PASS: occupied and missing iSCSI portals fail at startup without wildcard fallback')

server = start(True)
api('scan',401)
api('images',401)
api('cleanup',401,id='unknown',action='quarantine')
api('dashboard',401)
change('media_type',401,id=1,mode='ssd')
change('read_pulse',401,id=1,mode='on')
change('tcp_congestion',401,id=1,mode='reno')
api('optimize',401,apply=True)
api('schedule',401,daily='19:00')
api('canceloptimization',401)
api('login',403,source='https://other.invalid',password=password,code=code)
api('login',password=password,code=code)
dashboard = api('dashboard')
assert dashboard['setup_code_present'] is True and code not in json.dumps(dashboard)
assert 'setup_code_present' not in api('status')
assert dashboard['optimization']['daily'] == '' and dashboard['optimization']['timezone'] is None
api('optimize',403,source='https://other.invalid',apply=True)
assert dashboard['optimization']['idle_minutes'] == 0
api('schedule',409,daily='25:00')
api('schedule',409,daily='19:00',idle_minutes=10)
api('schedule',409,daily='',idle_minutes=2)
api('schedule',daily='',idle_minutes=10)
assert api('dashboard')['optimization']['idle_minutes'] == 10
api('schedule',daily='19:00')
legacy = api('dashboard')['optimization']
assert (legacy['daily'], legacy['timezone'], legacy['idle_minutes']) == ('19:00', 'UTC', 0)
api('schedule',409,daily='04:00',timezone='Invalid/City')
api('schedule',daily='04:00',timezone='Asia/Seoul')
seoul = api('dashboard')['optimization']
assert (seoul['daily'], seoul['timezone']) == ('04:00', 'Asia/Seoul')
api('schedule',daily='',timezone='Asia/Seoul')
location = dashboard['locations'][0]
assert location['sparse'] and location['reclaim'] and 0 < location['free'] <= location['total']
change('create',409,name='Large',location='default',gib=65536,ip='127.0.0.1',client=client,secret=secret)
limited = location['total'] == 96 * 2**20
change('create',name='Games',location='default',gib=1,ip='127.0.0.1',client=client,secret=secret,overcommit=limited)
image, = Path('/disks/.tgtdock').glob('*.raw')
assert image.stat().st_blocks*512 < image.stat().st_size
for apply in (False, True):
    api('optimize',apply=apply)
    job = api('dashboard')['optimization']
    assert job['state'] == 'empty' and job['skipped'] == 1 and not job['ids']


def inspect_images(compare=False):
    result = api('scan', compare=compare)
    for _ in range(150):
        if not result.get('scanning'):
            assert result['compared'] == compare
            return result
        time.sleep(.05)
        result = api('images')
    raise AssertionError('comparison timed out')


# Same logical bytes with different allocation; a change at the last byte must not match.
copy = image.parent/'copy.raw'
different = image.parent/'different.raw'
for path in (copy, different):
    with path.open('xb') as f:
        f.truncate(2**30)
        f.seek(-1, os.SEEK_END)
        f.write(b'\0' if path == copy else b'x')
link = image.parent/'link.raw'
link.symlink_to(copy)
hard = image.parent/'hard.raw'
hard.hardlink_to(different)
assert inspect_images()['skipped'] == 3
hard.unlink()
link.unlink()
api('scan',403,source='https://other.invalid')
result = inspect_images(True)
files = {r['name']:r for r in result['rows']}
assert len(files) == 3 and files[image.name]['disk'] == 'Games'
assert files[image.name]['group'] == files[copy.name]['group'] == 1
assert files[different.name]['group'] is None
api('cleanup',409,id=files[image.name]['id'],action='quarantine')
api('cleanup',409,id='../identity',action='quarantine')
api('cleanup',409,id=files[copy.name]['id'],action='purge',confirm=copy.name)
with different.open('r+b') as f:
    f.write(b'z')
api('cleanup',409,id=files[different.name]['id'],action='quarantine')
with copy.open('rb') as locked:
    fcntl.flock(locked, fcntl.LOCK_EX | fcntl.LOCK_NB)
    api('cleanup',409,id=files[copy.name]['id'],action='quarantine')
    assert copy.exists()
identity = image.parent/'identity'
expected_marker = identity.read_bytes()
identity.write_bytes(b'wrong-storage')
api('cleanup',409,id=files[copy.name]['id'],action='quarantine')
identity.write_bytes(expected_marker)
api('cleanup',id=files[copy.name]['id'],action='quarantine')
assert not copy.exists() and image.exists()
api('cleanup',409,id=files[copy.name]['id'],action='restore')
stop(server)
server = start()
api('login',password=password)
restored_schedule = api('dashboard')['optimization']
assert (restored_schedule['daily'], restored_schedule['timezone']) == ('', 'Asia/Seoul')
assert api('dashboard')['setup_code_present'] is False
held, = [r for r in inspect_images()['rows'] if r['quarantined']]
copy.write_bytes(b'keep')
api('cleanup',409,id=held['id'],action='restore')
assert copy.read_bytes() == b'keep'
copy.unlink()
api('cleanup',id=held['id'],action='restore')
assert copy.stat().st_size == 2**30
entry, = [r for r in inspect_images()['rows'] if r['name'] == copy.name]
api('cleanup',id=entry['id'],action='quarantine')
held, = [r for r in inspect_images()['rows'] if r['quarantined']]
api('cleanup',409,id=held['id'],action='purge',confirm='wrong.raw')
quarantined, = image.parent.glob('.tdq-*')
saved = quarantined.with_suffix('.saved')
quarantined.rename(saved)
quarantined.write_bytes(b'not the selected file')
api('cleanup',409,id=held['id'],action='purge',confirm=copy.name)
assert quarantined.read_bytes() == b'not the selected file'
quarantined.unlink()
saved.rename(quarantined)
held, = [r for r in inspect_images()['rows'] if r['quarantined']]
api('cleanup',id=held['id'],action='purge',confirm=copy.name)
assert not list(image.parent.glob('.tdq-*')) and image.exists() and different.exists()
different.unlink()
def check_pulse(mode, enabled):
    view = api('dashboard')
    assert view['disks'][0]['read_pulse'] == mode
    assert view['read_pulse_default'] == (os.getenv('TGTDOCK_READ_PULSE') == '1')
    if enabled is not None:
        params = subprocess.check_output(['tgtadm', '-m', 'target', '-o', 'show', '-t', '1'],
                                         env=dict(os.environ, TGT_IPC_SOCKET='/tmp/tgtdock/control'), timeout=5)
        for line in (b'nop_interval=10', b'nop_count=3', b'read_pulse=%d' % enabled):
            assert line in params.splitlines(), line


allowed = Path('/proc/sys/net/ipv4/tcp_allowed_congestion_control').read_text().split()
choices = [mode for mode in ('bbr', 'reno') if mode in allowed]
default_cc = os.getenv('TGTDOCK_TCP_CONGESTION')
if default_cc not in choices:
    default_cc = 'host'
assert dashboard['tcp_default'] == default_cc and dashboard['tcp_allowed'] == choices
assert api('dashboard')['disks'][0]['tcp_congestion'] == 'inherit'
for mode in {'bbr', 'reno'} - set(choices):
    change('tcp_congestion',409,id=1,mode=mode)
assert api('dashboard')['disks'][0]['tcp_congestion'] == 'inherit'
assert 'reno' in choices
change('tcp_congestion',id=1,mode='reno')
check_pulse('inherit', None)
assert api('dashboard')['disks'][0]['media_type'] == 'hdd'
change('media_type',id=1,mode='ssd')
change('read_pulse',409,id=999,mode='on')
change('read_pulse',id=1,mode='off')
change('publish',id=1)
check_pulse('off', False)
assert not inspect_images()['rows']
print('PASS: duplicate content, orphan protection, quarantine restart, restore, collision and purge')
row = api('dashboard')['disks'][0]
assert row['state']=='published',row
change('delete',409,id=1,confirm='Games')
change('grow',409,id=1,gib=2)

# Exercise real SCSI I/O, with the CHAP value in a private test file, not argv.
key = Path('/config/chap-test')
key.write_text(secret)
base, opts = iscsi(row, key)


def io(*ops):
    args = [flag for op in ops for flag in ('-c', op)]
    subprocess.run(base + args + [opts], check=True, timeout=15)


def wait_state(state, timeout=5):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if api('dashboard')['disks'][0]['state'] == state:
            return
        time.sleep(.1 if timeout == 5 else .5)
    raise AssertionError('disk did not reach ' + state)


def check_tcp(mode):
    row = api('dashboard')['disks'][0]
    assert row['connected'] and row['tcp_congestion'] == mode
    expected = default_cc if mode == 'inherit' else mode
    if expected == 'host':
        expected = Path('/proc/sys/net/ipv4/tcp_congestion_control').read_text().strip()
    # Inspect the server socket, not the persisted setting or the initiator.
    lines = subprocess.check_output(['ss', '-Htin', 'sport = :3260'], text=True, timeout=5).splitlines()
    assert len(lines) == 2 and expected in lines[1].split(), (expected, lines)
    return lines[0].split()[-1]


def check_media(mode, rate):
    assert api('dashboard')['disks'][0]['media_type'] == mode
    result = subprocess.check_output(
        ['iscsi-inq', '-i', client, '-e', '1', '-c', '177', f"iscsi://127.0.0.1/{row['target']}/1"],
        env=dict(os.environ, LIBISCSI_CHAP_USERNAME=row['user'], LIBISCSI_CHAP_PASSWORD=secret),
        text=True, timeout=8)
    assert f'Medium Rotation Rate:{rate}RPM' in result.splitlines(), result
    wait_state('published')


check_media('ssd', 1)
change('media_type',id=1,mode='hdd')
check_media('hdd', 7200)

# Keep a client logged in while checking session detection and removal guards.
with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as pc:
    try:
        wait_state('connected')
        change('unpublish',409,id=1)
        peer = check_tcp('reno')
        change('media_type',id=1,mode='ssd')
        assert check_tcp('reno') == peer and pc.poll() is None
        assert api('dashboard')['disks'][0]['media_type'] == 'ssd'
        for mode in ['inherit', *choices, 'reno']:
            change('tcp_congestion',id=1,mode=mode)
            assert check_tcp(mode) == peer
        for mode, enabled in [('on', True), ('off', False), ('inherit', os.getenv('TGTDOCK_READ_PULSE') == '1'), ('on', True)]:
            change('read_pulse',id=1,mode=mode)
            check_pulse(mode, enabled)
            assert api('dashboard')['disks'][0]['connected'] and pc.poll() is None
    finally:
        pc.communicate(b'quit\n', timeout=8)
    assert pc.returncode == 0
wait_state('published')
check_media('ssd', 1)
baseline = image.stat().st_blocks
io('write -P 0x5a 0 1M', 'write -P 0x6b 2M 1M', 'flush')
written = image.stat().st_blocks
assert written > baseline
stop(server)

# Hold an authenticated session past the shutdown warning, then log out normally.
with tempfile.TemporaryFile() as log:
    server = start(stderr=log)
    api('login',password=password)
    with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as pc:
        try:
            wait_state('connected')
            check_tcp('reno')
            server.terminate()
            time.sleep(32)
            assert server.poll() is None and targets(server) == [row['target']]
            output, _ = pc.communicate(b'read -P 0x5a 0 4k\nquit\n', timeout=8)
            assert pc.returncode == 0 and b'read 4096/4096' in output, output
        finally:
            if pc.poll() is None:
                pc.kill()
    assert server.wait(timeout=10) == 0
    assert not Path('/tmp/tgtdock/control.0').exists()
    log.seek(0)
    messages = log.read()
    assert messages.count(b'Shutdown waiting for target 1: client connected') == 1
    assert messages.count(b'shutdown still pending after 30s') == 1
    assert b'still has it nexus' not in messages
print('PASS: shutdown waited for logout, warned once and preserved active reads')

server = start()
api('dashboard',401)
api('login',password=password)
restored = api('dashboard')['disks'][0]
assert restored['target'] == row['target'] and restored['state'] == 'published'
check_media('ssd', 1)
print('PASS: default HDD, offline and live media changes, same session and restored VPD B1')
check_pulse('on', True)
change('tcp_congestion',id=1,mode='inherit')
assert api('dashboard')['disks'][0]['tcp_congestion'] == 'inherit'
print('PASS: TCP selection, same live socket, host fallback and restored login')
change('read_pulse',id=1,mode='inherit')
check_pulse('inherit', os.getenv('TGTDOCK_READ_PULSE') == '1')
print('PASS: offline, live and restored read pulse, including server default and liveness settings')
io('read -P 0x5a 0 1M', 'discard 0 1M', 'flush', 'read -P 0 0 1M', 'read -P 0x6b 2M 1M')
assert image.stat().st_blocks < written

# Crash only this test server's foreground tgtd, after a completed SCSI flush.
io('write -P 0x7c 4M 1M', 'flush')
inode = image.stat().st_ino
child, = Path(f'/proc/{server.pid}/task/{server.pid}/children').read_text().split()
assert os.readlink(f'/proc/{child}/exe') == '/usr/local/sbin/tgtd'
os.kill(int(child), signal.SIGKILL)
for _ in range(30):
    failed = api('dashboard')
    if not failed['ready']:
        break
    time.sleep(.1)
else:
    raise AssertionError('daemon failure not detected')
assert failed['disks'][0]['state'] == 'unknown'
api('scan',409)
change('unpublish',409,id=1)
stop(server)
server = start()
api('dashboard',401)
api('login',password=password)
restored, = api('dashboard')['disks']
assert restored['state'] == 'published' and restored['target'] == row['target']
assert any(e['kind'] == 'engine' for e in api('dashboard')['events']['records'])
assert image.stat().st_ino == inode and image.stat().st_size == 2**30
io('read -P 0 0 1M', 'read -P 0x6b 2M 1M', 'read -P 0x7c 4M 1M')

# Pause only the loopback initiator: TCP still ACKs, but iSCSI NOP replies stop.
def pause_client(pc):
    wait_state('connected')
    pc.send_signal(signal.SIGSTOP)
    assert os.WIFSTOPPED(os.waitpid(pc.pid, os.WUNTRACED)[1])


def client_sockets(pc):
    # A transparent reconnect must not count as surviving a short pause.
    return {s for f in Path(f'/proc/{pc.pid}/fd').iterdir()
            if (s := os.readlink(f)).startswith('socket:')}


with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as pc:
    try:
        pause_client(pc)
        sockets = client_sockets(pc)
        time.sleep(12)  # Miss one probe, then stay idle past the original expiry window.
        pc.send_signal(signal.SIGCONT)
        time.sleep(32)
        assert sockets and client_sockets(pc) == sockets
        assert api('dashboard')['disks'][0]['state'] == 'connected'
        output, _ = pc.communicate(b'read -P 0x7c 4M 4k\nquit\n', timeout=8)
        assert pc.returncode == 0 and b'read 4096/4096' in output, output
    finally:
        if pc.poll() is None:
            pc.kill()
wait_state('published')
print('PASS: short pause and idle NOP replies preserved the same client socket and data')

with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as pc:
    try:
        pause_client(pc)
        since = time.monotonic()
        other = ['iscsi-readcapacity16', '-i', client, 'iscsi://127.0.0.1/'+row['target']+'/1']
        auth = dict(os.environ, LIBISCSI_CHAP_USERNAME=row['user'], LIBISCSI_CHAP_PASSWORD=secret)
        assert subprocess.run(other, env=auth, capture_output=True, timeout=8).returncode != 0
        assert api('dashboard')['disks'][0]['state'] == 'connected'
        wait_state('published', timeout=50)
        elapsed = time.monotonic() - since
        assert 35 <= elapsed <= 50 and pc.poll() is None, elapsed
        assert b'1073741824' in subprocess.check_output(other, env=auth, timeout=8)
    finally:
        if pc.poll() is None:
            pc.kill()
wait_state('published')
io('read -P 0x7c 4M 1M')
assert any(e['kind'] == 'lost' and e['disk'] == 1 for e in api('dashboard')['events']['records'])
print(f'PASS: independent login blocked until silent session expired in {elapsed:.1f}s; data retained')

# Drop the client's TCP connection without sending an iSCSI logout.
with subprocess.Popen(base + [opts], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as pc:
    try:
        wait_state('connected')
        pc.kill()
        assert pc.wait(timeout=5) == -signal.SIGKILL
    finally:
        if pc.poll() is None:
            pc.kill()
wait_state('published')
io('read -P 0x7c 4M 1M', 'write -P 0x91 8M 4k', 'flush')
io('read -P 0x91 8M 4k')
print('PASS: client exit without logout, session cleanup and fresh login')

# Interrupt one large request only after observing a partially allocated range.
blocks = image.stat().st_blocks
with subprocess.Popen(base + ['-c', 'write -P 0xae 16M 32M', opts],
                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as writer:
    try:
        deadline = time.monotonic() + 8
        while image.stat().st_blocks == blocks:
            assert writer.poll() is None and time.monotonic() < deadline, 'no write progress'
            time.sleep(.001)
        os.killpg(server.pid, signal.SIGKILL)
        assert server.wait(timeout=5) == -signal.SIGKILL
        partial = (image.stat().st_blocks - blocks) * 512
        assert 0 < partial < 32 * 2**20, ('missed in-flight write', partial)
        assert writer.poll() != 0, 'partial write reported success before recovery'
        # Observe the original request across restart. Never submit a second write.
        server = start()
        try:
            outcome = writer.wait(timeout=15)
        except subprocess.TimeoutExpired:
            outcome = None
    finally:
        if writer.poll() is None:
            writer.kill()
api('login',password=password)
wait_state('published')
if outcome == 0:
    io('read -P 0xae 16M 32M')
    print('Client completed after reconnect; all 32 MiB verified')
else:
    print('Interrupted write unconfirmed:', 'pending at 15s' if outcome is None else 'I/O error')
assert targets(server) == [row['target']]
assert image.stat().st_ino == inode and image.stat().st_size == 2**30
io('read -P 0x6b 2M 1M', 'read -P 0x7c 4M 1M', 'read -P 0x91 8M 4k',
   'read -P 0 48M 4k', 'write -P 0x92 9M 4k', 'flush')
io('read -P 0x92 9M 4k', 'discard 16M 32M', 'flush')
print('PASS: previously flushed data and fresh I/O after mid-write kill; allocated bytes:', partial)

if limited:
    # Fill only the explicitly capped test mount, never the default tmpfs.
    with tempfile.TemporaryFile(dir='/disks') as filler:
        fs = os.fstatvfs(filler.fileno())
        assert fs.f_blocks * fs.f_frsize == 96 * 2**20
        os.posix_fallocate(filler.fileno(), 0, fs.f_bavail * fs.f_frsize)
        assert api('dashboard')['locations'][0]['free'] == 0
        change('create',409,name='Full',location='default',gib=1,ip='127.0.0.1',
               client=client,secret=secret,overcommit=True)
        result = subprocess.run(base + ['-c','write -P 0x8d 6M 4k',opts],
                                capture_output=True, timeout=15)
        assert result.returncode != 0 and b'write failed' in result.stdout + result.stderr
        io('read -P 0x7c 4M 1M', 'read -P 0 6M 4k')
    assert api('dashboard')['locations'][0]['free'] > 64 * 2**20
    io('write -P 0x8d 6M 4k', 'flush')
    io('read -P 0x8d 6M 4k', 'read -P 0x7c 4M 1M')
    print('PASS: full tmpfs, failed iSCSI write, retained data and successful retry')
else:
    print('SKIP: capacity test requires /disks tmpfs with size=96m')
key.unlink()
args=['iscsi-readcapacity16','-i',client,'iscsi://127.0.0.1/'+row['target']+'/1']
env=dict(os.environ, LIBISCSI_CHAP_USERNAME=row['user'], LIBISCSI_CHAP_PASSWORD=secret)
assert b'1073741824' in subprocess.check_output(args,env=env,timeout=5)
wrong = dict(env, LIBISCSI_CHAP_PASSWORD=secrets.token_hex(8))
assert subprocess.run(args,env=wrong,capture_output=True,timeout=8).returncode != 0
change('unpublish',id=1)
change('grow',id=1,gib=2,overcommit=limited)
assert image.stat().st_size==2**31
change('grow',409,id=1,gib=1)
change('delete',409,id=1,confirm='Wrong')
other=image.with_suffix('.saved')
image.rename(other)
assert api('dashboard')['disks'][0]['state']=='unavailable'
change('publish',409,id=1)
assert not image.exists()
image.symlink_to(other)
change('delete',409,id=1,confirm='Games')
assert other.stat().st_size == 2**31
image.unlink()
other.rename(image)
marker = image.parent/'identity'
original = marker.read_bytes()
marker.write_bytes(b'replaced')
change('publish',409,id=1)
change('delete',409,id=1,confirm='Games')
assert image.exists() and api('dashboard')['locations'][0]['free'] is None
marker.write_bytes(original)
change('delete',id=1,confirm='Games')
assert not image.exists() and not api('dashboard')['disks']

# Exercise a Debian-style IQN with the real target, not a kernel initiator.
linux_iqn = 'iqn.1993-08.org.debian:01:abc123def456'
linux_args = dict(name='Debian', location='default', gib=1, ip='127.0.0.1',
                  client=linux_iqn, secret=secret, overcommit=limited)
change('create', 409, **dict(linux_args, client='InitiatorName=' + linux_iqn))
change('create', 409, **dict(linux_args, ip='0.0.0.0'))
change('create', **linux_args)
disk, = api('dashboard')['disks']
assert disk['state'] == 'offline' and disk['client'] == linux_iqn
change('publish', id=disk['id'])
portal = api('dashboard')['portal']
assert portal == '127.0.0.1:3260'
for initiator in (linux_iqn, client):
    found = subprocess.check_output(['iscsi-ls', '-i', initiator, 'iscsi://' + portal], timeout=8)
    assert (disk['target'].encode() in found) == (initiator == linux_iqn)
args = ['iscsi-readcapacity16', '-i', linux_iqn, 'iscsi://' + portal + '/' + disk['target'] + '/1']
credentials = dict(env, LIBISCSI_CHAP_USERNAME=disk['user'])
assert subprocess.run(args, env=dict(credentials, LIBISCSI_CHAP_PASSWORD=secrets.token_hex(8)),
                      capture_output=True, timeout=8).returncode != 0
for _ in range(2):
    assert b'1073741824' in subprocess.check_output(args, env=credentials, timeout=8)
    wait_state('published')
change('unpublish', id=disk['id'])
change('delete', id=disk['id'], confirm=disk['name'])
print('PASS: Debian-style IQN, discovery ACL, CHAP rejection, LUN 1 and libiscsi reconnect')


def interrupt(proc, action, phase, label, gib, **kwargs):
    # Hold only the final offline update in the disposable DB. The bounded
    # query gives us time to kill the service without racing a fast tmpfs.
    with closing(sqlite3.connect('file:/config/.tgtdock/state.sqlite?mode=rw', uri=True)) as db:
        db.execute('''CREATE TRIGGER delay_completion BEFORE UPDATE OF data ON disks
            WHEN json_extract(NEW.data, '$.phase') = 'offline' BEGIN
            SELECT (WITH RECURSIVE pause(n) AS (VALUES(0) UNION ALL
                SELECT n+1 FROM pause WHERE n < 100000000) SELECT max(n) FROM pause);
            END''')
        with ThreadPoolExecutor(1) as pool:
            pending = pool.submit(change, action, gib=gib, **kwargs)
            for _ in range(300):
                if pending.done():
                    pending.result()
                    raise AssertionError('operation completed before interruption')
                record = db.execute('SELECT data FROM disks WHERE name=?', (label,)).fetchone()
                if record:
                    data = json.loads(record[0])
                    path = image.parent / (data['key'] + '.raw')
                    if data['phase'] == phase and path.exists() and path.stat().st_size == gib * 2**30:
                        break
                time.sleep(.01)
            else:
                raise AssertionError('interruption point not reached: ' + phase)
            before = path.stat()
            os.killpg(proc.pid, signal.SIGKILL)
            assert proc.wait(timeout=5) == -signal.SIGKILL
            assert isinstance(pending.exception(timeout=5), (ConnectionError, URLError))
        db.execute('DROP TRIGGER delay_completion')
    proc = start()
    api('dashboard',401)
    api('login',password=password)
    disk, = [d for d in api('dashboard')['disks'] if d['name'] == label]
    assert disk['phase'] == disk['state'] == 'offline' and disk['size'] == gib * 2**30, disk
    assert not targets(proc)
    change('publish',id=disk['id'])
    assert targets(proc) == [disk['target']]
    change('unpublish',id=disk['id'])
    assert path.stat().st_ino == before.st_ino and path.stat().st_size == before.st_size
    return proc


change('create',name='GrowTest',location='default',gib=1,ip='127.0.0.1',client=client,secret=secret,overcommit=limited)
growing, = api('dashboard')['disks']
original, = image.parent.glob('*.raw')
marker = secrets.token_bytes(4096)
with original.open('r+b') as f:
    f.seek(2**30 - len(marker))
    f.write(marker)
    f.flush()
    os.fsync(f.fileno())
server = interrupt(server, 'grow', 'growing', 'GrowTest', 2, id=growing['id'], overcommit=limited)
server = interrupt(server, 'create', 'creating', 'CreateTest', 1, name='CreateTest',
                   location='default', ip='127.0.0.1', client=client, secret=secret, overcommit=limited)
with original.open('rb') as f:
    f.seek(2**30 - len(marker))
    assert f.read(len(marker)) == marker
assert len(list(image.parent.glob('*.raw'))) == 2
stop(server)

# Simulate a legacy creation with no recorded inode and a mismatched grow intent.
with closing(sqlite3.connect('file:/config/.tgtdock/state.sqlite?mode=rw', uri=True)) as db:
    records = {name: json.loads(data) for name, data in db.execute('SELECT name,data FROM disks')}
    def replace_record(name, **fields):
        db.execute('UPDATE disks SET data=? WHERE name=?', (json.dumps(dict(records[name], **fields)), name))
        db.commit()
    replace_record('CreateTest', phase='creating', inode=0)
    replace_record('GrowTest', phase='growing', gib=1, grow_to=3)
    server = start()
    api('login', password=password)
    for disk in api('dashboard')['disks']:
        assert disk['state'] == 'review'
        change('publish',409,id=disk['id'])
        change('delete',409,id=disk['id'],confirm=disk['name'])
    assert not targets(server) and original.stat().st_size == 2**31
    stop(server)
    replace_record('GrowTest', phase='growing', grow_to=3)
    replace_record('CreateTest', phase='creating', inode=records['CreateTest']['inode'] + 1)
server = start()
api('login',password=password)
rows = {d['name']: d for d in api('dashboard')['disks']}
assert rows['GrowTest']['state'] == 'offline' and rows['GrowTest']['size'] == 2**31
assert rows['CreateTest']['state'] == 'review' and not targets(server)
assert original.stat().st_size == 2**31
api('logout')
api('dashboard',401)
stop(server)

# A stale socket is reusable after a crash, but an unexpected file is not.
control = Path('/tmp/tgtdock/control.0')
with socket.socket(socket.AF_UNIX) as listener:
    listener.bind(str(control))
    listener.listen(1)
    for kind in ('live', 'symlink', 'file'):
        if kind == 'symlink':
            control.unlink()
            control.symlink_to(original)
        elif kind == 'file':
            control.unlink()
            control.write_bytes(b'keep')
        identity = control.lstat().st_ino
        result = subprocess.run(['sh','/app/start.sh'], timeout=8, capture_output=True,
                                env=dict(os.environ, WEB_IP='127.0.0.1', ISCSI_IP='127.0.0.1'))
        assert result.returncode > 0 and b'Unexpected or active TGT control socket' in result.stderr
        assert control.lstat().st_ino == identity
assert control.read_bytes() == b'keep'
print('PASS: control socket reuse, clean shutdown and collision guards')
print('PASS: TLS enrollment, origin and session enforcement, sparse disk, CHAP, restart, tgtd crash recovery, interrupted create/grow, I/O integrity, UNMAP, offline growth and deletion guards')
