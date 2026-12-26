"""Fresh, disposable boundary-test root only. Never point at existing disks."""
from contextlib import closing
import ctypes
import fcntl
import os
from pathlib import Path
import signal
import socket
import struct
import time
from test_support import Wire, api, change, client, code, password, secret, start, stop

assert socket.if_nameindex() == [(1, 'lo')] and os.getuid() != 0
for root in ['/config', '/disks', '/disks/extra']:
    assert any(line.split()[4] == root and ' - tmpfs ' in line for line in Path('/proc/self/mountinfo').read_text().splitlines())
    assert {p.name for p in Path(root).iterdir()} == ({'extra'} if root == '/disks' else set())
assert Path('/boundary-fault.so').is_file()
os.environ['LD_PRELOAD'] = '/boundary-fault.so'
M, G = 1 << 20, 1 << 30
home = Path('/config/.tgtdock')
held, reading = Path('/tmp/hold-read'), Path('/tmp/reading')


def launch(first=False):
    proc = start(first)
    api('login', password=password, code=code if first else None)
    return proc


def row(id):
    return api('dashboard')['disks'][id-1]


def finish(id, expected):
    for _ in range(120):
        view = api('dashboard')
        if not view['scan']:
            disk = view['disks'][id-1]
            check = disk['integrity']
            assert check['state'] == expected, check
            if expected in ('matched', 'recorded', 'mismatch'):
                assert check['checked'] == disk['size']
            return check
        time.sleep(.04)
    raise AssertionError('scan did not finish')


def scan(id, expected='matched'):
    api('integrity', id=id, confirm=f'Disk{id}' if expected == 'recorded' else None)
    return finish(id, expected)


def write(path, pos, data):
    with path.open('r+b') as f:
        f.seek(pos)
        f.write(data)


def pause():
    reading.unlink(missing_ok=True)
    held.touch()
    api('integrity', id=1)
    for _ in range(200):
        if reading.exists():
            return
        time.sleep(.01)
    raise AssertionError('missing paused checksum read')


proc = launch(True)
for id in (1, 2):
    options = dict(locations=['default','extra'], part_gib=1) if id == 2 else {}
    change('create', name=f'Disk{id}', location='default', ip='127.0.0.1', client=client,
           secret=secret, overcommit=True, gib=2, **options)
    api('integrity', 409, id=id)
    api('integrity', 409, id=id, confirm='wrong')
raw, = Path('/disks/.tgtdock').glob('*.raw')
left, = Path('/disks/.tgtdock').glob('*.part')
right, = Path('/disks/extra/.tgtdock').glob('*.part')
write(raw, 19, b'abc')
write(raw, G*2-1, b'Z')
write(left, G-1, b'L')
write(right, 0, b'R')
for id in (1, 2):
    scan(id, 'recorded')
stop(proc)
proc = launch()
for id in (1, 2):
    scan(id)
print('PASS: offline RAW and split baselines survived restart, including sparse ends')
write(raw, 20, b'x')
write(raw, M+9, b'A')
with raw.open('r+b') as f:
    assert ctypes.CDLL(None).fallocate(f.fileno(), 3, ctypes.c_longlong(2*G-M), ctypes.c_longlong(M)) == 0
write(left, G-1, b'x')
write(right, 0, b'y')
stamps = [p.stat().st_ctime_ns for p in (raw,left,right)]
for id, expected in [(1,[0,M,2*G-M]), (2,[G-M,G])]:
    for _ in range(2):
        check = scan(id, 'mismatch')
        assert check['differences'] == len(expected) and check['offsets'] == expected
assert stamps == [p.stat().st_ctime_ns for p in (raw,left,right)]
print('PASS: same-size corruption, data to zero, zero to data, two sides of boundary; source untouched')
right.rename('/disks/extra/held')
api('integrity', 409, id=2)
right.touch()
os.truncate(right, G)
api('integrity', 409, id=2)
right.unlink()
Path('/disks/extra/held').rename(right)
assert row(2)['integrity']['state'] == 'unverified'
with raw.open('rb') as f:
    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    api('integrity', 409, id=1)
for id in (1,2):
    scan(id, 'recorded')
key = row(1)['target'].split(':')[-1]
manifest, = home.glob('checks-'+key+'-*')
original = manifest.read_bytes()
assert original.startswith(b'TDI1') and len(original) == 36+2*40
for data in [original[:-1], original+b'X', original[:45]+bytes([original[45]^1])+original[46:],
             original[:36]+original[-40:]+original[36:76]]:
    manifest.write_bytes(data)
    assert row(1)['integrity']['state'] == 'unverified'
    scan(1, 'unverified')
manifest.rename(home/'held')
api('integrity', 409, id=1)
manifest.write_bytes(original)
api('integrity', 409, id=1)
manifest.unlink()
(home/'held').rename(manifest)
manifest.write_bytes(original)
scan(1)
# Bound pressure to the disposable /config tmpfs. Keep the trusted generation.
with (home/'fill').open('wb') as f:
    info = os.statvfs(home)
    os.posix_fallocate(f.fileno(),0,info.f_bavail*info.f_frsize - 6*M)
    api('integrity',id=1,confirm='Disk1')
    finish(1, 'unverified')
(home/'fill').unlink()
assert manifest.read_bytes() == original
scan(1)
print('PASS: missing/replaced parts, locked source, missing/replaced/torn/altered/reordered baseline refused')
pause()
for op, args in [('optimize',dict(apply=False)),('scan',dict(compare=True)),('integrity',dict(id=2))]:
    api(op,409,**args)
change('publish',409,id=1)
change('delete',409,id=1,confirm='Disk1')
change('grow',409,id=1,gib=3,overcommit=True)
api('cancelintegrity',id=1)
held.unlink()
finish(1, 'cancelled')
pause()
write(raw, 39, b'm')
held.unlink()
finish(1, 'unverified')
scan(1, 'mismatch')
pause()
os.killpg(proc.pid, signal.SIGKILL)
assert proc.wait(timeout=5) == -signal.SIGKILL
held.unlink()
proc = launch()
assert row(1)['integrity']['state'] == 'unverified'
assert row(1)['integrity']['differences'] == 1
scan(1, 'mismatch')
print('PASS: conflicting maintenance, cancel, mutation during scan, process kill and retained mismatch')
change('publish',id=1)
api('integrity',409,id=1,confirm='Disk1')
with closing(Wire(row(1))) as c:
    api('integrity',409,id=1)
    assert row(1)['integrity']['stale'] == 'publish'
    c.io(data=b'w'*4096)
    c.io(size=0)
    assert c.io() == b'w'*4096
    # SCSI UNMAP: the published baseline must already be stale, even before TRIM.
    param = struct.pack('!HH4xQI4x', 22, 16, 0, 8)
    req = bytearray(48)
    req[:2] = b'\x01\xa1'
    req[7], req[9], req[32], req[40] = len(param), 1, 0x42, len(param)
    struct.pack_into('!IIII', req, 16, c.sn, len(param), c.sn, c.status)
    c.sock.sendall(req + param)
    c.sn += 1
    assert c.result() == (c.sn-1, b'') and c.io() == bytes(4096)
    c.logout()
change('unpublish',id=1)
assert row(1)['integrity']['stale'] == 'publish'
api('integrity',409,id=1)
scan(1,'recorded')
scan(1)
change('grow',id=2,gib=3,overcommit=True)
assert row(2)['integrity']['stale'] == 'growth'
api('integrity',409,id=2)
scan(2,'recorded')
scan(2)
change('delete',id=1,confirm='Disk1')
assert not list(home.glob('checks-'+key+'-*'))
stop(proc)
print('PASS: published and connected refusal; stale before write/UNMAP and after growth; explicit reset')
