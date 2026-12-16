"""Destructive checks only in a fresh, isolated api-test root with two disposable Btrfs mounts."""
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
import json
import os
from pathlib import Path
import sqlite3
import secrets
import subprocess
import time
from test_support import api, change, client, code, iscsi, password, start, stop, targets

mounts = Path('/proc/self/mountinfo').read_text().splitlines()
for path, kind in [('/config', 'tmpfs'), ('/disks', 'btrfs'), ('/disks/extra', 'btrfs')]:
    assert any(line.split()[4] == path and f' - {kind} ' in line for line in mounts)
    assert {p.name for p in Path(path).iterdir()} == ({'extra'} if path == '/disks' else set())
assert Path('/disks').stat().st_dev != Path('/disks/extra').stat().st_dev
assert {line.split(':')[0].strip() for line in Path('/proc/net/dev').read_text().splitlines()[2:]} == {'lo'}
server = start(True)
api('login', password=password, code=code)
key = Path('/config/test-key')
key.write_text(secrets.token_hex(8))
options = dict(name='Parts', gib=500, location='default', locations=['default', 'extra'],
               part_gib=4, ip='127.0.0.1', client=client, secret=key.read_text(), overcommit=True)
for invalid in [dict(part_gib=2), dict(locations=['default', 'default']), dict(locations=['default', '../x']),
                dict(locations=['default', 'absent']), dict(gib=4097, part_gib=1), dict(overcommit=False)]:
    change('create', 409, **(options | invalid))
change('create', **options)


def row():
    return api('dashboard')['disks'][0]


def parts():
    return sorted([*Path('/disks/.tgtdock').glob('*.part'), *Path('/disks/extra/.tgtdock').glob('*.part')])


def io(*commands):
    args = [arg for command in commands for arg in ('-c', command)]
    run = subprocess.run(base + args + [opts], capture_output=True, timeout=20)
    assert run.returncode == 0, (run.stdout[-240:], run.stderr[-240:])
    return run.stdout


def optimize(ids=(1,)):
    api('optimize', apply=True)
    for _ in range(200):
        job = api('dashboard')['optimization']
        if job['state'] != 'running':
            assert job['state'] == 'done' and job['ids'] == list(ids) and not job['cache_failed'], job
            return job
        time.sleep(.05)
    raise AssertionError('optimization timeout')


def connected_growth(disk, old, new):
    # Keep one real session. qemu-io caches its initial geometry, so use the
    # api-test image's libiscsi7 directly to inspect Unit Attention and capacity.
    lib = c.CDLL('libiscsi.so.7')
    ptr, integer = c.c_void_p, c.c_int

    class Task(c.Structure):  # prefix of struct scsi_task, libiscsi 1.19
        _fields_ = [('status', integer), ('cdb_fields', integer * 3), ('cdb', c.c_ubyte * 16),
                    ('residual_status', integer), ('residual', c.c_size_t),
                    ('sense_type', c.c_ubyte), ('key', integer), ('ascq', integer),
                    ('sense_specific', c.c_ubyte * 4), ('length', integer), ('data', ptr)]

    lib.iscsi_create_context.restype = ptr
    ctx = ptr(lib.iscsi_create_context(client.encode()))
    assert ctx.value
    lib.iscsi_set_noautoreconnect.restype = None
    lib.iscsi_set_noautoreconnect(ctx, 1)
    assert not lib.iscsi_set_timeout(ctx, 8)
    assert not lib.iscsi_set_session_type(ctx, 2)
    assert not lib.iscsi_set_targetname(ctx, disk['target'].encode())
    assert not lib.iscsi_set_initiator_username_pwd(ctx, disk['user'].encode(), key.read_bytes())
    assert not lib.iscsi_full_connect_sync(ctx, b'127.0.0.1:3260', 1)
    alerts = []

    def command(fn, *args):
        fn.restype = c.POINTER(Task)
        for _ in range(2):
            task = fn(ctx, 1, *args)
            assert task, fn.__name__
            try:
                t = task.contents
                if t.status == 2 and t.key == 6 and t.ascq == 0x2a09:
                    alerts.append(t.ascq)
                    continue  # retry a command rejected by CAPACITY DATA HAS CHANGED
                assert t.status == 0, (fn.__name__, t.status, t.key, t.ascq)
                if t.length:
                    assert 0 < t.length <= 65536
                    return c.string_at(t.data, t.length)
                return
            finally:
                lib.scsi_free_scsi_task(task)
        raise AssertionError('repeated capacity notification')

    def capacity():
        buf = command(lib.iscsi_readcapacity16_sync)
        return (int.from_bytes(buf[:8], 'big') + 1) * int.from_bytes(buf[8:12], 'big')

    def check(offset, pattern):
        lba = c.c_uint64(offset // 512)
        data = bytes([pattern]) * 65536
        args = (len(data), 512, 0, 0, 1, 0, 0)
        command(lib.iscsi_write16_sync, lba, data, *args)
        assert command(lib.iscsi_read16_sync, lba, *args) == data

    assert row()['state'] == 'connected' and capacity() == old << 30
    change('grow', 409, id=1, gib=old, overcommit=True)
    change('grow', 409, id=1, gib=new, overcommit=False)
    assert capacity() == old << 30 and not alerts
    writes = 0
    with ThreadPoolExecutor(max_workers=1) as pool:
        pending = pool.submit(change, 'grow', id=1, gib=new, overcommit=True)
        while not pending.done():
            check(2 << 20, 0xa0 + writes % 16)
            writes += 1
        pending.result()
    assert writes and capacity() == new << 30 and alerts == [0x2a09], (writes, alerts)
    assert row()['state'] == 'connected'
    check((old << 30) - 32768, 0xb1)
    check((new << 30) - 65536, 0xb2)
    assert not lib.iscsi_logout_sync(ctx)
    lib.iscsi_destroy_context(ctx)
    print('PASS: live writes, one capacity notification, same-session readback', writes, flush=True)
    return 0xa0 + (writes - 1) % 16


initial = row()
layout = initial['split']
assert initial['state'] == 'offline' and layout['count'] == 125 and initial['size'] == 500 << 30
assert 0 < layout['placement'][0] < layout['placement'][1] and sum(layout['placement']) == 500, layout
before = {p: p.stat().st_ino for p in parts()}
assert len(before) == 125 and all(p.stat().st_size == 4 << 30 and p.stat().st_blocks == 0 for p in before)
assert not api('scan', compare=False)['rows']
change('publish', id=1)
base, opts = iscsi(initial, key)
capacity = subprocess.check_output(['iscsi-readcapacity16', '-i', client,
    'iscsi://127.0.0.1/' + initial['target'] + '/1'], timeout=10,
    env=dict(os.environ, LIBISCSI_CHAP_USERNAME=initial['user'], LIBISCSI_CHAP_PASSWORD=key.read_text()))
assert str(500 << 30).encode() in capacity, capacity
boundary = (4 << 30) - 65536
last = (500 << 30) - 65536
io(f'read -P 0 {boundary} 128k', f'write -P 0x54 {boundary} 128k', 'write -P 0x72 0 64k',
   f'write -P 0x73 {last} 64k', 'flush', f'read -P 0x54 {boundary} 128k')
# Verify actual part bytes independently of TGT's read translation.
written = [p for p in parts() if p.stat().st_blocks]
assert len(written) == 3 and len({p.stat().st_dev for p in written}) == 2
for offset in (0, boundary):
    hits = []
    for p in written:
        with p.open('rb') as f:
            f.seek(offset)
            if f.read(65536) == b'\x54' * 65536:
                hits.append(p)
    assert len(hits) == 1
print('PASS: 500 GiB, 125 sparse files, weighted allocation and cross-part read/write', layout, flush=True)
first = optimize()
assert first['scanned'] == 4 * 65536 and first['matched'] == 0, first
assert optimize()['scanned'] == 0
io(f'write -P 0x67 {(4 << 30)-512} 1024', 'flush')
updated = optimize()
assert updated['scanned'] == 2 * 65536 and updated['reused'] == 1, updated
io(f'discard {boundary} 128k', 'flush', f'read -P 0 {boundary} 128k', 'read -P 0x72 0 64k')
assert optimize()['scanned'] == 0
# Repeated block in every part guarantees matches on both mounts, never across mounts.
io(*[f'write -P 0x37 {(i * 4 << 30) + 131072} 64k' for i in range(6)], 'flush')
shared = optimize()
assert shared['matched'] == 4 * 65536 and shared['scanned'] == 6 * 65536, shared
io('write -P 0x39 128k 64k', 'flush', f'read -P 0x37 {(4 << 30) + 131072} 64k')
print('PASS: split change tracking, discard and same-mount sharing', flush=True)
stop(server)
server = start()
api('login', password=password)
assert row()['state'] == 'published' and row()['target'] == initial['target']
io('read -P 0x39 128k 64k', f'read -P 0x73 {last} 64k')
change('grow', id=1, gib=501, overcommit=True)
assert row()['state'] == 'published' and row()['size'] == 501 << 30
assert optimize()['reused'] == 1
pattern = connected_growth(initial, 501, 506)
assert row()['split']['count'] == 128 and all(p.stat().st_ino == inode for p, inode in before.items())
assert optimize()['reused'] == 1
stop(server)
server = start()
api('login', password=password)
assert row()['state'] == 'published' and row()['size'] == 506 << 30
io(f'read -P {pattern} 2M 64k', f'read -P 0xb1 {(501 << 30) - 32768} 64k',
   f'read -P 0xb2 {(506 << 30) - 65536} 64k')
cut = (501 << 30) - 512
io(f'write -P 0x61 {cut} 1024', 'flush', f'read -P 0x61 {cut} 1024', f'read -P 0x73 {last} 64k')
missing = written[0]
held = missing.with_suffix('.raw')
missing.rename(held)
assert row()['state'] == 'unavailable'
change('grow', 409, id=1, gib=507, overcommit=True)
denied = subprocess.run(base + ['-c', 'length', opts], capture_output=True, timeout=15)
assert denied.returncode != 0, 'login accepted an incomplete disk'
stop(server)
server = start()
api('login', password=password)
assert not targets(server) and not missing.exists() and row()['state'] == 'unavailable'
change('unpublish', id=1)
assert not api('scan', compare=False)['rows'], 'a renamed part was offered for RAW cleanup'
change('delete', 409, id=1, confirm='Parts')
assert len(parts()) == 127
with missing.open('xb') as fake:
    fake.truncate(held.stat().st_size)
change('publish', 409, id=1)
assert not targets(server)
missing.unlink()
held.rename(missing)
change('publish', id=1)
io('read -P 0x72 0 64k', f'read -P 0x61 {cut} 1024')
# Renaming a part changes ctime; rescan it before measuring the RAW disk alone.
assert optimize()['reused'] == 1
# An ordinary RAW disk can share a block with a local part, not a remote one.
change('create', name='Single', gib=1, location='default', client=client,
       ip='127.0.0.1', secret=key.read_text(), overcommit=True)
raw = api('dashboard')['disks'][1]
assert not raw['split']
change('publish', id=raw['id'])
change('grow', 409, id=raw['id'], gib=2, overcommit=True)
base, opts = iscsi(raw, key)
io('write -P 0x37 0 64k', 'flush')
mixed = optimize((1, raw['id']))
assert mixed['scanned'] == mixed['matched'] == 65536, mixed
io('write -P 0x40 0 64k', 'flush')
change('unpublish', id=raw['id'])
change('delete', id=raw['id'], confirm='Single')
base, opts = iscsi(initial, key)
io(*[f'read -P 0x37 {(i * 4 << 30) + 131072} 64k' for i in range(1, 6)])
print('PASS: mixed RAW and split optimization with independent writes and deletion', flush=True)
# Fail the final SQLite update after TGT prepared a private suffix. It must
# never become visible, even on restart. Preserve uncommitted files for review.
with sqlite3.connect('/config/.tgtdock/state.sqlite') as db:
    db.execute('''CREATE TRIGGER fail_growth BEFORE UPDATE ON disks
        WHEN json_extract(OLD.data, '$.phase') = 'growing_live'
        AND json_extract(NEW.data, '$.gib') = 507
        BEGIN SELECT RAISE(ABORT, 'test failure'); END''')
existing = set(parts())
change('grow', 409, id=1, gib=507, overcommit=True)
assert row()['phase'] == 'growing_live'
assert b'506 GiB' in io('length')
stop(server)
with sqlite3.connect('/config/.tgtdock/state.sqlite') as db:
    db.execute('DROP TRIGGER fail_growth')
    record = json.loads(db.execute('SELECT data FROM disks WHERE id=1').fetchone()[0])
    assert record['grow_to'] == 507 and record['split']['parts'][-1]['inode'] == 0
server = start()
api('login', password=password)
assert row()['state'] == 'published' and row()['size'] == 506 << 30
io(f'read -P 0xb2 {(506 << 30) - 65536} 64k')
orphan, = set(parts()) - existing
assert not orphan.stat().st_blocks
# Model the opposite interruption: save the complete verified fixture layout
# but leave TGT at 506 GiB. No second growth or implicit rollback is safe.
suffix = record['split']['parts'][-1]
assert orphan.stem == suffix['key'] and orphan.stat().st_size == 1 << 30
suffix['inode'] = orphan.stat().st_ino
record.update(phase='published', gib=507, grow_to=None)
with sqlite3.connect('/config/.tgtdock/state.sqlite') as db:
    db.execute('UPDATE disks SET data=? WHERE id=1', (json.dumps(record),))
assert row()['state'] == 'review' and b'506 GiB' in io('length')
change('grow', 409, id=1, gib=508, overcommit=True)
stop(server)
server = start()
api('login', password=password)
assert row()['state'] == 'published' and b'507 GiB' in io('length')
io(f'read -P 0xb2 {(506 << 30) - 65536} 64k', f'read -P 0 {506 << 30} 64k')
change('unpublish', id=1)
change('grow', id=1, gib=508, overcommit=True)
assert row()['state'] == 'offline' and row()['size'] == 508 << 30
print('PASS: pre-commit failure, committed size mismatch, both restart paths and offline growth', flush=True)
change('delete', 409, id=1, confirm='wrong')
change('delete', id=1, confirm='Parts')
assert not parts() and not api('dashboard')['disks']
assert not list(Path('/config/.tgtdock').glob('blocks-v2-*'))
assert not list(Path('/config/.tgtdock').glob('dirty-*'))
stop(server)
print('PASS: restart, append-only growth, short part boundary, missing/replaced part refusal and deletion')
