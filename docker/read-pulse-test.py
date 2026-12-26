"""Wire checks for the disposable, loopback-only read-pulse image."""
import os
from pathlib import Path
import select
import socket
import struct
import subprocess
import tempfile
import time

assert os.getuid() != 0 and socket.if_nameindex() == [(1, 'lo')]
assert int(Path('/proc/self/status').read_text().split('CapEff:')[1].split()[0], 16) == 0
client = 'iqn.1991-05.com.microsoft:pulse-test'
target = 'iqn.2026-01.local.tgtdock:pulse-test'
pattern = bytes(range(256)) * 256
tail = b'\x5a' * 4096


def receive(sock):
    def exact(size):
        data = bytearray()
        while len(data) < size:
            part = sock.recv(size - len(data))
            assert part, 'unexpected EOF'
            data.extend(part)
        return data

    header = exact(48)
    length = int.from_bytes(header[5:8], 'big')
    assert header[4] == 0 and length <= len(pattern)
    return header, exact((length + 3) & ~3)[:length]


def login(sock, initiator=None, iqn=None, user=None, secret=None, *, tsih=0, cid=0, session=None):
    def exchange(flags, text):
        req = bytearray(48)
        req[:2] = bytes([0x43, flags])
        req[5:8] = len(text).to_bytes(3, 'big')
        req[8:14] = b'\x80\0\0\0\0\x01'
        struct.pack_into('!H', req, 14, tsih)
        struct.pack_into('!III', req, 16, 1, cid << 16, 1)
        sock.sendall(req + text + bytes(-len(text) % 4))
        h, data = receive(sock)
        assert h[0] == 0x23 and h[36:38] == b'\0\0', h.hex()
        return h, data

    text = f'InitiatorName={initiator or client}\0SessionType=Normal\0TargetName={iqn or target}\0'.encode()
    if user:
        import hashlib
        exchange(0, text + b'AuthMethod=CHAP\0')
        _, data = exchange(0, b'CHAP_A=5\0')
        keys = dict(k.split(b'=', 1) for k in bytes(data).split(b'\0') if k)
        challenge = bytes.fromhex(keys[b'CHAP_C'][2:].decode())
        response = hashlib.md5(bytes([int(keys[b'CHAP_I'])]) + secret.encode() + challenge).hexdigest()
        h, _ = exchange(0x81, f'CHAP_N={user}\0CHAP_R=0x{response}\0'.encode())
        assert h[1] == 0x81
        text = b''
    for _ in range(3):
        h, data = exchange(0x87, text)
        if h[1] == 0x87:
            if session is not None:
                session.tsih = int.from_bytes(h[14:16], 'big')
            return int.from_bytes(h[24:28], 'big') + 1
        text = b''.join(k + b'\0' for k in data.split(b'\0') if k and not k.startswith(b'TargetPortalGroupTag='))
    raise AssertionError('login did not transition')


def command(sock, sn, status, read, prefix=b''):
    req = bytearray(48)
    req[:2] = bytes([1, 0xc1 if read else 0x81])
    req[9] = 1  # LUN 1
    struct.pack_into('!IIII', req, 16, sn + 1, len(pattern) if read else 0, sn, status)
    if read:  # READ(10); otherwise TEST UNIT READY
        req[32] = 0x28
        req[40] = len(pattern) // 512
    sock.sendall(prefix + req)
    result = bytearray()
    while True:
        h, data = receive(sock)
        assert h[16:20] == req[16:20] and h[0] in (0x21, 0x25), h.hex()
        if h[0] == 0x25:
            result.extend(data)
            if not h[1] & 1:
                continue
        assert int.from_bytes(h[24:28], 'big') == status, h.hex()
        if read:
            assert h[3] == 0 and result == pattern
        return status + 1


def media_inquiry(adm):
    # Re-query VPD B1 on one session; a new login would hide stale live responses.
    with socket.create_connection(('127.0.0.1', 3260), timeout=3) as sock:
        status = command(sock, 1, login(sock), False)
        for sn, rate in enumerate((7200, 1, 7200), 2):
            adm('-m', 'logicalunit', '-o', 'update', '-t', '1', '-l', '1', '-P', f'rotation_rate={rate}')
            req = bytearray(48)
            req[:2] = b'\x01\xc1'
            req[9] = 1
            struct.pack_into('!IIII', req, 16, sn + 1, 64, sn, status)
            req[32:38] = bytes([0x12, 1, 0xb1, 0, 64, 0])
            sock.sendall(req)
            h, data = receive(sock)
            assert h[0] == 0x25 and h[1] & 1 and h[3] == 0, h.hex()
            assert data[1] == 0xb1 and int.from_bytes(data[4:6], 'big') == rate, data.hex()
            status += 1


def mixed_reads():
    # Queue worker and 4 KiB requests together. Match completions by ITT, not issue order.
    with socket.create_connection(('127.0.0.1', 3260), timeout=3) as sock:
        status = command(sock, 1, login(sock), False)
        pending = {2: pattern, 3: tail, 4: pattern[:4096]}
        for sn, data in pending.items():
            req = bytearray(48)
            req[:2] = b'\x01\xc1'
            req[9] = 1
            struct.pack_into('!IIII', req, 16, sn, len(data), sn, status)
            if sn == 3:
                struct.pack_into('!BBQI', req, 32, 0x88, 0, 2040, 8)  # READ(16), final block
            else:
                req[32] = 0x28
                req[40] = len(data) // 512
            sock.sendall(req)
        while pending:
            h, data = receive(sock)
            tag = int.from_bytes(h[16:20], 'big')
            assert h[0] == 0x25 and data and pending[tag].startswith(data)
            pending[tag] = pending[tag][len(data):]
            if h[1] & 1:
                assert h[3] == 0 and not pending.pop(tag)
                assert int.from_bytes(h[24:28], 'big') == status
                status += 1


def exercise(enabled, adm):
    with socket.create_connection(('127.0.0.1', 3260), timeout=2) as sock:
        status = login(sock)
        # Consume power-on unit attention; neither login nor TUR should pulse.
        status = command(sock, 1, status, False)
        assert not select.select([sock], [], [], .04)[0]
        for sn, expected in enumerate((enabled, not enabled, enabled, True), 2):
            if sn > 2:
                adm('-m', 'target', '-o', 'update', '-t', '1', '-n', 'read_pulse', '-v', str(int(expected)))
            status = command(sock, sn, status, True)
            if expected:
                h, data = receive(sock)
                assert h[:2] == b'\x20\x80' and not data
                assert h[16:24] == b'\xff' * 8
                stat, exp, maximum = struct.unpack_from('!III', h, 24)
                assert (stat, exp) == (status, sn + 1) and maximum >= exp
            assert not select.select([sock], [], [], .08)[0], 'unexpected or repeated pulse'
        status = command(sock, 6, status, False)
        assert not select.select([sock], [], [], .04)[0]
        command(sock, 7, status, True)  # close with a pending timer


def exercise_probes():
    with socket.create_connection(('127.0.0.1', 3260), timeout=4) as sock:
        status = command(sock, 1, login(sock), False)
        previous = None
        for sn in (2, 3):
            h, data = receive(sock)
            assert h[:2] == b'\x20\x80' and not data and h[16:20] == b'\xff' * 4
            tag = h[20:24]
            assert tag != b'\xff' * 4 and tag != previous
            reply = bytearray(48)
            reply[:2] = b'\x40\x80'  # Immediate NOP-Out, no CmdSN advance.
            reply[16:20] = b'\xff' * 4
            struct.pack_into('!II', reply, 24, sn, status)
            reply[20:24] = tag
            # Queue a synchronous TUR behind the no-response NOP-Out in one write.
            # It must not need the next one-second probe to re-enable transmission.
            sock.settimeout(.5)
            status = command(sock, sn, status, sn == 3, reply)
            sock.settimeout(4)
            previous = tag
        h, _ = receive(sock)
        assert h[0] == 0x20 and h[20:24] != previous
        reply[20:24] = previous  # A stale reply must not renew the next probe.
        struct.pack_into('!II', reply, 24, 4, status)
        sock.sendall(reply)
        assert sock.recv(1) == b'', 'expected expiry after a missed probe'


def run(setting, probes=False):
    with tempfile.TemporaryDirectory() as directory:
        image = Path(directory) / 'test.raw'
        contents = (pattern * 16)[:-4096] + tail
        image.write_bytes(contents)
        env = dict(os.environ, TGT_IPC_SOCKET=directory + '/control')
        env.pop('TGTDOCK_READ_PULSE', None)
        if setting is not None:
            env['TGTDOCK_READ_PULSE'] = setting

        def adm(*args):
            subprocess.run(['tgtadm', '--lld', 'iscsi', *args], env=env, check=True, timeout=3)

        with subprocess.Popen(['tgtd', '-f', '--iscsi', 'portal=127.0.0.1:3260'], env=env) as daemon:
            try:
                for _ in range(100):
                    assert daemon.poll() is None
                    if Path(directory + '/control.0').is_socket():
                        break
                    time.sleep(.02)
                adm('-m', 'target', '-o', 'new', '-t', '1', '-T', target)
                adm('-m', 'logicalunit', '-o', 'new', '-t', '1', '-l', '1', '-b', str(image))
                for flag, value in (('-Q', client), ('-I', '127.0.0.1')):
                    adm('-m', 'target', '-o', 'bind', '-t', '1', flag, value)
                if probes:
                    for name in ('nop_count', 'nop_interval'):
                        adm('-m', 'target', '-o', 'update', '-t', '1', '-n', name, '-v', '1')
                    exercise_probes()
                else:
                    exercise(setting == '1', adm)
                    if setting == '0':
                        mixed_reads()
                        media_inquiry(adm)
                time.sleep(.05)
                assert daemon.poll() is None and image.read_bytes() == contents
                adm('-m', 'target', '-o', 'delete', '-t', '1')
                adm('-m', 'system', '-o', 'delete')
                assert daemon.wait(timeout=5) == 0
            finally:
                if daemon.poll() is None:
                    daemon.kill()
        print('PASS: loopback read, sequence, idle and disconnect; setting', setting, 'probes', probes)


if __name__ == '__main__':
    for setting in (None, '0', 'true', '1'):
        run(setting)
    run('0', probes=True)
