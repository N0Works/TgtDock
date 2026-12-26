"""Real unsupported-filesystem test, then explicitly emulated FICLONE for protocol faults."""
from contextlib import closing
from http.client import RemoteDisconnected
from pathlib import Path
import os
import socket
import time
from urllib.error import URLError
from test_support import Wire, api, change, client, code, password, secret, start, stop, targets

assert socket.if_nameindex() == [(1, 'lo')] and os.getuid() != 0
for root in ['/config', '/disks', '/disks/extra']:
    assert any(line.split()[4] == root and ' - tmpfs ' in line for line in Path('/proc/self/mountinfo').read_text().splitlines())
    assert {p.name for p in Path(root).iterdir()} == ({'extra'} if root == '/disks' else set())
assert Path('/boundary-fault.so').is_file()
G = 1 << 30
roots = [Path('/disks/.tgtdock'),Path('/disks/extra/.tgtdock')]


def boot(first=False):
    proc = start(first)
    api('login',password=password,code=code if first else None)
    return proc


def row(id):
    return api('dashboard')['disks'][id-1]


def wait(id):
    for _ in range(150):
        view = api('dashboard')
        if not view['scan']:
            return view['disks'][id-1]
        time.sleep(.04)
    raise AssertionError('snapshot worker timed out')


def snap(id, action, uid=None, status=200, **fields):
    req = dict(id=id,action=action)
    if uid:
        req['snapshot'] = uid
    if action in ('restore','delete'):
        req.update(confirm='Disk'+str(id),confirm_id=uid)
    req.update(fields)
    api('snapshot',status,request=req)
    return wait(id)['snapshots']


def crash(point, action, uid=None):
    global proc
    marker = Path('/tmp/exit-'+point)
    marker.touch()
    try:
        snap(2,action,uid)
    except (RemoteDisconnected,ConnectionError,URLError):
        pass
    assert proc.wait(timeout=5)==74
    marker.unlink()
    proc = boot()
    assert not targets(proc)
    assert api('dashboard')['previous_stop']=='running'


def data(file, at=0):
    with file.open('rb') as f:
        f.seek(at)
        return f.read(4096)


def write(file, pattern, at=0):
    with file.open('r+b') as f:
        f.seek(at)
        f.write(pattern)


def policy(d):
    return [d[k] for k in ('client','target','ip','user','size','media_type','read_pulse','tcp_congestion')]


proc = boot(True)
for id in [1,2]:
    options = dict(locations=['default','extra'],part_gib=1) if id==2 else {}
    change('create',name='Disk'+str(id),location='default',gib=2,ip='127.0.0.1',client=client,
           secret=secret,overcommit=True,**options)
raw, = roots[0].glob('*.raw')
left, = roots[0].glob('*.part')
right, = roots[1].glob('*.part')
A,B,C = (os.urandom(4096) for _ in range(3))
write(raw,A)
write(left,A,G-4096)
write(right,B)
for id in (1,2):
    assert not snap(id,'create',status=409)
assert not any(list(root.glob('.snapshot-*')) for root in roots)
assert data(raw)==A and data(left,G-4096)==A and data(right)==B
stop(proc)
print('PASS: actual tmpfs refused Reflink without full-copy fallback or exposed files')

os.environ['LD_PRELOAD']='/boundary-fault.so'
Path('/tmp/mock-clone').touch()
proc = boot()
for id in (1,2):
    original = policy(row(id))
    item, = snap(id,'create')
    uid = item['id']
    assert item['state']=='ready' and not item['recovery']
    assert snap(id,'verify',uid)[0]['state']=='verified'
    change('delete',409,id=id,confirm='Disk'+str(id))
    snap(id,'restore',uid,409,confirm='wrong')
    snap(id,'delete',uid,409,confirm_id='wrong')
    change('publish',id=id)
    with closing(Wire(row(id))) as c:
        snap(id,'create',status=409)
        snap(id,'restore',uid,409)
        c.io(0 if id==1 else G-4096,C)
        if id==2:
            c.io(G,C)
        c.io(size=0)
        c.logout()
    change('unpublish',id=id)
    api('integrity',id=id,confirm='Disk'+str(id))
    assert wait(id)['integrity']['state']=='recorded'
    if id==2:
        second=roots[1]/f'.snapshot-{uid}-1'
        second.rename(roots[1]/'held.raw')
        assert all(r['name']!='held.raw' for r in api('scan')['rows'])
        snap(id,'restore',uid,409)
        snap(id,'delete',uid,409)
        assert data(left,G-4096)==data(right)==C
        (roots[1]/'held.raw').rename(second)
        assert snap(id,'verify',uid)[0]['state']=='verified'
        saved = second.stat()
        write(second,C)
        os.utime(second,ns=(saved.st_atime_ns,saved.st_mtime_ns))
        assert snap(id,'restore',uid)[0]['state']=='review'
        assert data(left,G-4096)==data(right)==C
        write(second,B)
        os.utime(second,ns=(saved.st_atime_ns,saved.st_mtime_ns))
        assert snap(id,'verify',uid)[0]['state']=='verified'
        fill=roots[1]/'fill'
        with fill.open('wb') as f:
            info=os.statvfs(roots[1])
            os.posix_fallocate(f.fileno(),0,info.f_bavail*info.f_frsize - 60*(1<<20))
            snap(id,'restore',uid,409)
            snap(id,'create',status=409)
        fill.unlink()
        print('PASS: emulated clone, missing/altered second part, orphan protection and real low-space refusal')
    recovery,selected=snap(id,'restore',uid)
    assert recovery['recovery'] and recovery['state']=='ready' and selected['id']==uid
    d=row(id)
    assert d['state']=='offline' and d['integrity']['stale']=='restore' and policy(d)==original
    old=recovery['id']
    assert data(roots[0]/f'.snapshot-{old}-0',0 if id==1 else G-4096)==C
    assert snap(id,'verify',old)[0]['state']=='verified'
    stop(proc)
    proc=boot()
    assert not targets(proc) and row(id)['state']=='offline'
    change('publish',id=id)
    with closing(Wire(row(id))) as c:
        assert c.io(0 if id==1 else G-4096)==A
        if id==2:
            assert c.io(G)==B
        c.logout()
    change('unpublish',id=id)
    snap(id,'delete',old)
    assert not snap(id,'delete',uid)
    assert data(raw)==A and (data(left,G-4096),data(right))==(A,B)
    print('PASS: emulated clone, intact selected set, original retained, authenticated restore and deletion',id)

crash('link','create')
partial,=row(2)['snapshots']
assert partial['state']=='creating'
snap(2,'restore',partial['id'],409)
assert not snap(2,'delete',partial['id'])
item,=snap(2,'create')
crash('unlink','delete',item['id'])
assert row(2)['snapshots'][0]['state']=='deleting'
snap(2,'restore',item['id'],409)
assert not snap(2,'delete',item['id'])
print('PASS: emulated clone, kill during creation and deletion; partial sets unusable, explicit cleanup only')
item,=snap(1,'create')
change('grow',id=1,gib=3,overcommit=True)
snap(1,'restore',item['id'],409)
assert raw.stat().st_size==3*G and data(raw)==A
assert not snap(1,'delete',item['id'])
item,=snap(2,'create')
# Exclude automatic engine recovery while the scan holds disk locks.
held = Path('/tmp/hold-read')
held.touch()
api('snapshot',request=dict(id=2,action='verify',snapshot=item['id']))
for _ in range(200):
    if Path('/tmp/reading').exists(): break
    time.sleep(.01)
assert Path('/tmp/reading').exists()
change('publish',409,id=2)
api('optimize',409,apply=False)
assert api('dashboard')['scan']['snapshot']
import signal
child, = Path(f'/proc/{proc.pid}/task/{proc.pid}/children').read_text().split()
assert os.readlink(f'/proc/{child}/exe') == '/usr/local/sbin/tgtd'
os.kill(int(child),signal.SIGKILL)
for _ in range(100):
    if not api('dashboard')['ready']: break
    time.sleep(.05)
assert not api('dashboard')['ready']
time.sleep(6)
assert not api('dashboard')['ready']
held.unlink()
assert wait(2)['snapshots'][0]['state']=='review'
stop(proc)
proc=boot()
assert snap(2,'verify',item['id'])[0]['state']=='verified'
print('PASS: snapshot exclusion and engine exit during verification; manual restart and recheck required')
write(left,C,G-4096)
write(right,C)
crash('exchange','restore',item['id'])
d=row(2)
assert d['phase']=='restoring' and d['state']=='review'
recovery=d['snapshots'][0]
assert recovery['state']=='restoring'
assert data(left,G-4096)==A and data(right)==C
assert data(roots[0]/f".snapshot-{recovery['id']}-0",G-4096)==C
for action in ('publish','unpublish'):
    change(action,409,id=2)
change('delete',409,id=2,confirm='Disk2')
snap(2,'delete',recovery['id'],409)
api('integrity',409,id=2,confirm='Disk2')
assert not targets(proc) and data(raw)==A
stop(proc)
print('PASS: emulated clone, growth cannot shrink; interrupted exchange fenced, original recoverable and unrelated RAW intact')
