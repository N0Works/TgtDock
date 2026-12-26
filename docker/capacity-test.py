"""Use only in the network-isolated api-test image with empty disposable mounts."""
from contextlib import closing
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
from test_support import api, change, client, code, iscsi, password, secret, start, stop

MIB = 1 << 20
mounts = {line.split()[4]: line.split(' - ')[1].split()[0]
          for line in Path('/proc/self/mountinfo').read_text().splitlines()}
assert {s.split(':')[0].strip() for s in Path('/proc/net/dev').read_text().splitlines()[2:]} == {'lo'}
assert mounts['/config'] == 'tmpfs' and not any(Path('/config').iterdir())
assert {p.name for p in Path('/disks').iterdir()} == {'extra'} and not any(Path('/disks/extra').iterdir())
limited = mounts['/disks'] == 'tmpfs'
if limited:
    assert mounts['/disks/extra'] == 'tmpfs'
    for root in ['/disks','/disks/extra']:
        fs = os.statvfs(root)
        assert fs.f_blocks * fs.f_frsize == 160*MIB
else:
    assert mounts['/disks'] in ('ext4', 'xfs') and '/disks/extra' not in mounts
    assert os.statvfs('/disks').f_bavail * os.statvfs('/disks').f_frsize > 1024*MIB


def loc(name='default'):
    return next(l for l in api('dashboard')['locations'] if l['id'] == name)


def reserve(release=False, expected=200):
    change('reserve', expected, location='default', release=release)


def restart():
    global server
    stop(server)
    server = start()
    api('login', password=password)


server = start(True)
reserve(expected=401)
api('login', password=password, code=code)
api('change', 403, source='https://other.invalid', request=dict(action='reserve', location='default', release=False))
change('reserve',409,location='../config',release=False)
reserve(True,409)
path = Path('/disks/.tgtdock/.reserve')
assert loc()['reserve']['state'] == 'none' and not path.exists()
reserve()
assert loc()['reserve']['state'] == 'held' and path.stat().st_blocks*512 >= 16*MIB
reserve(expected=409)
restart()
assert loc()['reserve']['state'] == 'held'
reserve(True)
assert loc()['reserve']['released'] > 0 and path.stat().st_size == 4096
reserve()
assert loc()['reserve']['state'] == 'held'
print('PASS: measured allocation, restart, manual release and replenishment', mounts['/disks'])

# Do not touch an impostor, alternate link or file repurposed in place.
saved = path.with_suffix('.saved')
path.rename(saved)
path.write_bytes(b'unrelated')
reserve(True,409)
assert loc()['reserve']['state'] == 'review' and path.read_bytes() == b'unrelated'
path.unlink()
path.symlink_to(saved)
reserve(True,409)
path.unlink()
path.hardlink_to(saved)
reserve(True,409)
path.unlink()
saved.rename(path)
with path.open('r+b') as f:
    f.seek(8192)
    f.write(b'x')
    f.flush()
    reserve(True,409)
    f.seek(8192)
    assert f.read(1)==b'x'
    f.seek(8192)
    f.write(b'\0')
assert path.stat().st_size == 16*MIB + 4096
print('PASS: replaced, linked and modified files preserved')

if limited:
    params = dict(gib=1, location='default', ip='127.0.0.1', client=client, secret=secret, overcommit=True)
    split = dict(locations=['default','extra'], part_gib=1)
    change('create',name='Raw',**params)
    change('create',name='Split',**params,**split)
    change('publish',id=2)
    row = api('dashboard')['disks'][1]
    key = Path('/config/chap-test')
    key.write_text(secret)
    base, opts = iscsi(row,key)
    with tempfile.TemporaryFile(dir='/disks') as f:
        def leave(mib):
            f.truncate(0)
            fs = os.fstatvfs(f.fileno())
            os.posix_fallocate(f.fileno(),0,fs.f_bavail*fs.f_frsize - mib*MIB)
        with subprocess.Popen(base+[opts],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as pc:
            for _ in range(50):
                if api('dashboard')['disks'][1]['connected']:
                    break
                time.sleep(.05)
            else:
                raise AssertionError('missing active session')
            for mib,expected in [(79,'warning'),(64,'critical'),(70,'critical'),(73,'warning'),(88,'warning'),(89,'normal'),(0,'critical')]:
                leave(mib)
                assert loc()['pressure']==expected and loc('extra')['pressure']=='normal'
                if expected=='critical':
                    change('create',409,name='Blocked',**params)
                    change('create',409,name='BlockedSplit',**params,**split)
                    for disk in [1,2]:
                        change('grow',409,id=disk,gib=2,overcommit=True)
            assert len(api('dashboard')['disks'])==2
            change('create',name='Extra',**(params | {'location':'extra'}))
            assert api('dashboard')['disks'][1]['connected']
            out,_ = pc.communicate(b'write -P 0x50 0 4k\nread -P 0x50 0 4k\nquit\n',timeout=8)
            assert pc.returncode==0 and b'read 4096/4096' in out and b'wrote 4096/4096' in out
        print('PASS: independent thresholds, no overcommit bypass, other storage and live I/O preserved')
        change('unpublish',id=2)
        restart()
        assert loc()['release_only'] and loc()['free']==0
        change('publish',409,id=1)
        reserve(True)
        assert not loc()['release_only'] and loc()['reserve']['released']==16*MIB
        assert loc()['free']==16*MIB and loc()['sparse']
        reserve(expected=409)
        assert loc()['reserve']['state']=='released'
    reserve()
    assert loc()['reserve']['state']=='held'
    print('PASS: full tmpfs restart, release-only access, reprobe and safe refill')

stop(server)
with closing(sqlite3.connect('file:/config/.tgtdock/state.sqlite?mode=rw', uri=True)) as db:
    db.execute("UPDATE reserves SET phase='releasing' WHERE location='default'")
    db.commit()
server = start()
api('login',password=password)
assert loc()['reserve']['state']=='review'
reserve(True,409)
reserve(expected=409)
assert path.stat().st_size==16*MIB+4096
stop(server)
print('PASS: interrupted operation preserved for review')
