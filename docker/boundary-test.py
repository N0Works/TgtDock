"""Disposable split-LUN wire and crash tests. Requires boundary-fault.so only for injection."""
from contextlib import contextmanager
import os
from pathlib import Path
import runpy
import socket
import struct
import subprocess
import tempfile
import time

wire = runpy.run_path(str(Path(__file__).with_name('read-pulse-test.py')))
receive = wire['receive']
M, G = 1 << 20, 1 << 30
left, right = Path('/disks'), Path('/disks/extra')
for folder, size, names in [(left, 96, {'extra'}), (right, 88, set())]:
    assert any(line.split()[4] == str(folder) and ' - tmpfs ' in line
               for line in Path('/proc/self/mountinfo').read_text().splitlines())
    fs = os.statvfs(folder)
    assert fs.f_blocks * fs.f_frsize == size * M and {p.name for p in folder.iterdir()} == names
    (folder / '.tgtdock').mkdir(mode=0o700)
base = Path('/tmp/tgtdock')
base.mkdir(mode=0o700)
key = 'd' * 32
manifest = base / (key + '.parts')
redo = left / '.tgtdock' / ('.redo-' + key)
inject = Path('/tmp/inject')
paused = Path('/tmp/paused')
env = dict(os.environ, TGT_IPC_SOCKET=str(base / 'control'))
if Path('/boundary-fault.so').exists():
    env['LD_PRELOAD'] = '/boundary-fault.so'
parts = [folder / '.tgtdock' / (letter * 32 + '.part') for letter, folder in zip('abc', [left, right, left])]
for part in parts:
    with part.open('xb') as f:
        f.truncate(G)
raw = left / 'other.raw'
raw.write_bytes(b'R' * 4096)


def layout(path=manifest, count=2):
    text = f'TDS1 {count} {count * G}\n'
    for p in parts[:count]:
        st = p.stat()
        loc = 'extra' if p == parts[1] else 'default'
        text += f'{loc} {p.stem} {st.st_dev} {st.st_ino} {st.st_size}\n'
    path.write_text(text)


def adm(*args, fail=False):
    r = subprocess.run(['tgtadm', '--lld', 'iscsi', *args], env=env, capture_output=True, timeout=3)
    assert bool(r.returncode) == fail, (args, r.stderr)
    return r.stdout


@contextmanager
def daemon(other=False, blocked=False):
    sock = base / 'control.0'
    sock.unlink(missing_ok=True)
    with subprocess.Popen(['tgtd', '-f', '--iscsi', 'portal=127.0.0.1:3260'], env=env) as proc:
        try:
            for _ in range(150):
                assert proc.poll() is None
                if sock.is_socket():
                    break
                time.sleep(.01)
            for tid, image in [('1', manifest)] + ([('2', raw)] if other else []):
                adm('-m', 'target', '-o', 'new', '-t', tid, '-T', wire['target'] + tid)
                adm('-m', 'logicalunit', '-o', 'new', '-t', tid, '-l', '1', '-b', str(image), fail=blocked)
                if blocked:
                    break
                adm('-m', 'logicalunit', '-o', 'update', '-t', tid, '-l', '1', '-P', 'thin_provisioning=1')
                for flag, value in [('-Q', wire['client']), ('-I', '127.0.0.1')]:
                    adm('-m', 'target', '-o', 'bind', '-t', tid, flag, value)
            yield proc
        finally:
            if proc.poll() is None:
                proc.kill()


class Session:
    def __init__(self, tid='1'):
        self.sock = socket.create_connection(('127.0.0.1', 3260), timeout=3)
        login = wire['login']
        login.__globals__['target'] = wire['target'] + tid
        self.status = wire['command'](self.sock, 1, login(self.sock), False)
        self.sn = 2

    def send(self, op, data=b'', size=0, flags=0, start=G-4096, length=8192):
        req = bytearray(48)
        req[:2] = bytes([1, 0xc1 if size else 0xa1 if data else 0x81])
        req[9] = 1
        struct.pack_into('!IIII', req, 16, self.sn, size or len(data), self.sn, self.status)
        struct.pack_into('!BBQI', req, 32, op, flags, start // 512, length // 512)
        if op == 0x42:
            req[34:48] = bytes(14)
            struct.pack_into('!H', req, 39, len(data))
        if op == 0x12:
            req[32:48] = bytes([op, 1, 0xb0, 0, size]) + bytes(11)
        if op == 0x35:
            req[33:48] = bytes(15)
        inline = data if len(data) <= 8192 else b''
        req[5:8] = len(inline).to_bytes(3, 'big')
        self.sock.sendall(req + inline)
        sent = len(inline)
        while sent < len(data):
            h, _ = receive(self.sock)
            pos, n = struct.unpack_from('!II', h, 40)
            assert h[0] == 0x31 and pos == sent and 0 < n <= len(data) - sent, h.hex()
            for seq, off in enumerate(range(pos, pos+n, 8192)):
                chunk = data[off:min(off+8192, pos+n)]
                out = bytearray(48)
                out[0], out[1], out[9] = 5, 0x80 if off+len(chunk) == pos+n else 0, 1
                out[5:8] = len(chunk).to_bytes(3, 'big')
                out[16:24] = h[16:24]
                struct.pack_into('!III', out, 28, self.status, 0, seq)
                struct.pack_into('!I', out, 40, off)
                self.sock.sendall(out + chunk)
                sent += len(chunk)
        self.sn += 1
        return self.sn - 1

    def result(self, fail=False):
        h, data = receive(self.sock)
        assert h[0] in (0x21, 0x25) and h[1] & 0x80 and bool(h[3]) == fail, (h.hex(), data[:24].hex())
        assert int.from_bytes(h[24:28], 'big') == self.status
        self.status += 1
        return int.from_bytes(h[16:20], 'big'), data

    def io(self, *args, fail=False, **kwargs):
        tag = self.send(*args, **kwargs)
        got, data = self.result(fail)
        assert got == tag
        return data


def readback(expected):
    half = len(expected) // 2
    with parts[0].open('rb') as a, parts[1].open('rb') as b:
        assert a.read(4096) == b'A' * 4096
        a.seek(G-half)
        assert a.read(half) == expected[:half] and b.read(half) == expected[half:]
        b.seek(M)
        assert b.read(4096) == b'B' * 4096
    assert raw.read_bytes() == b'R' * 4096


layout()
new = b'm' * 8192
with daemon(True):
    s = Session()
    s.io(0x8a, b'A' * 4096, start=0, length=4096)
    s.io(0x8a, b'B' * 4096, start=G+M, length=4096)
    s.io(0x35)
    limits = s.io(0x12, size=64)
    assert int.from_bytes(limits[8:12], 'big') == 32768 and int.from_bytes(limits[24:28], 'big') == 1
    for folder, remaining in [(right, 0), (left, 160*1024)]:
        with tempfile.TemporaryFile(dir=folder) as filler:
            fs = os.fstatvfs(filler.fileno())
            os.posix_fallocate(filler.fileno(), 0, fs.f_bavail * fs.f_frsize - remaining)
            s.io(0x8a, b'm' * 131072, start=G-65536, length=131072, fail=True)
            readback(bytes(131072))
            assert not redo.exists()
    parts[1].rename(right / 'saved')
    try:
        s.io(0x8a, new, fail=True)
        assert not redo.exists()
    finally:
        (right / 'saved').rename(parts[1])
    readback(bytes(131072))
    s.io(0x8a, b'm' * 131072, start=G-65536, length=131072, flags=8)
    readback(b'm' * 131072)
    print('PASS: 128 KiB preflight, log + data budget, missing second part, FUA and VPD')
    s.io(0x93, b'Z' * 512)
    readback(b'Z' * 8192)
    s.io(0x93, b'X' * 512, flags=2, fail=True)
    def unmap(*offsets):
        desc = b''.join(struct.pack('!QI4x', off // 512, 16) for off in offsets)
        return struct.pack('!HH4x', len(desc)+6, len(desc)) + desc
    s.io(0x42, unmap(0, G), fail=True)
    readback(b'Z' * 8192)
    s.io(0x42, unmap(G-4096))
    readback(bytes(8192))
    print('PASS: WRITE SAME, unsupported flags, UNMAP and multi-part descriptors')
    if 'LD_PRELOAD' in env:
        token = 'e' * 32
        layout(base / ('grow-' + token), 3)
        def grow(op, fail=False):
            adm('-m', 'logicalunit', '-o', 'update', '-t', '1', '-l', '1', '-P', 'td_grow='+op+token, fail=fail)
        grow('P')
        other = Session('2')
        inject.write_text('p6')
        tags = {s.send(0x8a, new)}
        for _ in range(200):
            if paused.exists():
                break
            time.sleep(.005)
        assert paused.exists()
        tags.add(s.send(0x8a, b'L' * 4096, length=4096))
        tags.add(s.send(0x35))
        tags.add(s.send(0x88, size=8192))
        grow('C', fail=True)
        assert other.io(0x88, size=4096, start=0, length=4096) == b'R' * 4096
        import select
        assert not select.select([s.sock], [], [], .05)[0]
        inject.unlink()
        expected = b'L' * 4096 + new[4096:]
        results = dict(s.result() for _ in tags)
        assert results.keys() == tags and results[max(tags)] == expected and not redo.exists()
        readback(expected)
        grow('C')
        assert b'LUN 1 bytes: 3221225472' in adm('-m', 'target', '-o', 'show')
        other.sock.close()
        print('PASS: paused boundary blocks overlapping write, flush, read and growth, not another LUN')
    s.sock.close()


def recover(fault=None, expected=0):
    if fault:
        inject.write_text(fault)
    try:
        r = subprocess.run(['tgtd', '--td-recover', str(manifest)], env=env, timeout=4)
        assert r.returncode == expected, (fault, expected, r.returncode)
    finally:
        inject.unlink(missing_ok=True)


def interrupt(fault, op=0x8a):
    with daemon() as proc:
        s = Session()
        s.io(0x8a, new if op == 0x42 else bytes(8192), flags=8)
        inject.write_text(fault)
        try:
            if op == 0x42:
                s.io(op, unmap(G-4096), fail=True)
            else:
                s.io(op, new if op == 0x8a else new[:512], fail=True)
            assert fault[0] != 'x'
            assert b'Recovery required: Yes' in adm('-m', 'target', '-o', 'show')
            s.io(0x88, size=8192, fail=True)
            s.io(0x8a, b'!' * 4096, length=4096, fail=True)
            s.io(0x35, fail=True)
        except AssertionError as error:
            if fault[0] != 'x' or str(error) != 'unexpected EOF':
                raise
            assert proc.wait(timeout=3) == 73, fault
        finally:
            inject.unlink()
            s.sock.close()


if 'LD_PRELOAD' in env:
    for point in ('x1', 'x2', 's1', 's2'):
        interrupt(point)
        evidence = redo.read_bytes()
        for _ in range(2):
            recover(expected=1)
            assert redo.read_bytes() == evidence
            readback(bytes(8192))
        with daemon(blocked=True):
            pass
        redo.unlink()  # Discard only this deliberately torn fixture.
    print('PASS: interrupted and short header/payload retained; no publication or replay')
    for point in [f'x{i}' for i in range(3, 11)] + ['n6', 's5', 's6', 'e3', 'e4', 'e7', 'e8', 'e9', 'e10']:
        interrupt(point)
        if point.endswith('10'):
            assert not redo.exists()
        else:
            assert redo.stat().st_mode & 0o777 == 0o600
            recover()
        readback(new)
        assert not redo.exists()
    print('PASS: process exit, ENOSPC, short data writes, failed sync/unlink and quarantine')
    interrupt('x6')
    evidence = redo.read_bytes()
    for pos in (0, 32, 56, 100, len(evidence)-1):
        broken = bytearray(evidence)
        broken[pos] ^= 1
        redo.write_bytes(broken)
        recover(expected=1)
        assert redo.read_bytes() == broken
    redo.write_bytes(evidence)
    saved = right / 'saved'
    parts[1].rename(saved)
    with parts[1].open('xb') as f:
        f.truncate(G)
    layout()  # Even if the handoff now authorizes this replacement, the redo must not.
    recover(expected=1)
    assert redo.read_bytes() == evidence and parts[1].stat().st_blocks == 0
    parts[1].unlink()
    saved.rename(parts[1])
    layout(count=3)
    for point in ('x1', 'x2', 'x3', 's4', 'x4', 'x5', 'e5', 'x6', 'e6', 'x7'):
        recover(point, 73 if point[0] == 'x' else 1)
        assert redo.read_bytes() == evidence
    recover('x8', 73)
    assert not redo.exists()
    readback(new)
    assert parts[2].stat().st_blocks == 0
    print('PASS: corrupt record and replaced image refused, repeated recovery through appended layout')
    for op in (0x93, 0x42):
        interrupt('e6' if op == 0x93 else 'e5', op)
        recover()
        readback(new if op == 0x93 else bytes(8192))
    print('PASS: compact repeat and punch replay')
