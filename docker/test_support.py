"""Loopback helpers for the isolated api-test image."""
import json
import os
from pathlib import Path
import secrets
import runpy
import socket
import struct
import ssl
import subprocess
import time
from urllib.request import Request, urlopen
from urllib.error import HTTPError, URLError

origin = 'https://127.0.0.1:8326'
code, password, secret = secrets.token_hex(12), secrets.token_hex(12), secrets.token_hex(8)
client = 'iqn.1991-05.com.microsoft:test'
cookie = ''


def api(op, expected=200, source=origin, **kwargs):
    global cookie
    req = Request(origin+'/api', json.dumps(dict(op=op, **kwargs)).encode(), {
        'Content-Type':'application/json', 'Origin':source, 'X-TgtDock':'1', 'Cookie':cookie})
    try:
        response = urlopen(req, context=ssl._create_unverified_context(), timeout=8)
    except HTTPError as error:
        response = error
    with response:
        body = response.read().decode()
        assert response.code == expected, (op, response.code, body[:180])
        assert password not in body and secret not in body
        if response.headers.get('Set-Cookie'):
            cookie = response.headers['Set-Cookie'].split(';')[0]
        return json.loads(body)


def change(action, expected=200, **args):
    api('change', expected, request=dict(action=action, **args))


def start(first=False, *, stderr=None):
    env = dict(os.environ, WEB_IP='127.0.0.1', ISCSI_IP='127.0.0.1')
    if first:
        env['SETUP_CODE'] = code
    proc = subprocess.Popen(['sh','/app/start.sh'], env=env, start_new_session=True, stderr=stderr)
    for _ in range(100):
        assert proc.poll() is None, 'server exited'
        try:
            assert api('status')['setup'] == first
            assert Path('/tmp/tgtdock/control.0').is_socket()
            return proc
        except URLError:
            time.sleep(.1)
    raise AssertionError('server unavailable')


def stop(proc):
    proc.terminate()
    assert proc.wait(timeout=15) == 0
    assert not Path('/tmp/tgtdock/control.0').exists()


def iscsi(row, key):
    opts = (f"driver=iscsi,transport=tcp,portal=127.0.0.1:3260,target={row['target']},lun=1,"
            f"initiator-name={client},user={row['user']},password-secret=chap")
    base = ['qemu-io', '--object', f'secret,id=chap,file={key}', '--image-opts', '-d', 'unmap']
    return base, opts


class Wire:
    """Small authenticated initiator for isolated immediate writes and readback."""
    def __init__(self, row, *, tsih=0, cid=0, password=None):
        wire = runpy.run_path(str(Path(__file__).with_name('read-pulse-test.py')))
        self.receive = wire['receive']
        self.sock = socket.create_connection(('127.0.0.1', 3260), timeout=4)
        try:
            status = wire['login'](self.sock, client, row['target'], row['user'], password or secret,
                                   tsih=tsih, cid=cid, session=self)
            self.status = wire['command'](self.sock, 1, status, False)
            self.sn = 2
        except BaseException:
            self.sock.close()
            raise

    def send(self, offset=0, data=None, size=4096):
        # READ(16), WRITE(16) or SYNCHRONIZE CACHE(10).
        req = bytearray(48)
        if data is not None:
            size = len(data)
        assert 0 <= size <= 8192 and not (offset | size) % 512
        req[:2] = bytes([1, 0x81 if not size else 0xc1 if data is None else 0xa1])
        req[5:8] = len(data or b'').to_bytes(3, 'big')
        req[9] = 1
        struct.pack_into('!IIII', req, 16, self.sn, size, self.sn, self.status)
        opcode = 0x35 if not size else 0x88 if data is None else 0x8a
        struct.pack_into('!BBQI', req, 32, opcode, 0, offset // 512, size // 512)
        self.sock.sendall(req + (data or b''))
        self.sn += 1
        return self.sn - 1

    def nop(self, h):
        assert h[0] == 0x20 and h[16:20] == b'\xff'*4
        if h[20:24] == b'\xff'*4:
            return False
        reply = bytearray(48)
        reply[:2] = b'\x40\x80'
        reply[16:24] = h[16:24]
        struct.pack_into('!II', reply, 24, self.sn, self.status)
        self.sock.sendall(reply)
        return True

    def result(self, logout=False):
        while True:
            h, body = self.receive(self.sock)
            if h[0] != 0x20:
                break
            self.nop(h)
        assert (h[0] == 0x26 and not h[2] if logout else h[0] in (0x21, 0x25)) and h[3] == 0, h.hex()
        assert int.from_bytes(h[24:28], 'big') == self.status
        self.status += 1
        return int.from_bytes(h[16:20], 'big'), body

    def io(self, offset=0, data=None, size=4096):
        expected = self.send(offset, data, size)
        tag, body = self.result()
        assert tag == expected
        return body

    def logout(self):
        req = bytearray(48)
        req[:2] = b'\x06\x80'
        struct.pack_into('!I4xII', req, 16, self.sn, self.sn, self.status)
        self.sock.sendall(req)
        tag, body = self.result(logout=True)
        assert tag == self.sn and not body
        self.close()

    def close(self):
        self.sock.close()


def targets(proc):
    ipc, = [v.split(b'=',1)[1] for v in Path(f'/proc/{proc.pid}/environ').read_bytes().split(b'\0')
            if v.startswith(b'TGT_IPC_SOCKET=')]
    listing = subprocess.check_output(['tgtadm','-m','target','-o','show'],
                                      env=dict(os.environ, TGT_IPC_SOCKET=ipc.decode()), timeout=5)
    assert not listing or listing.startswith(b'Target ')
    return [line.split(': ',1)[1] for line in listing.decode().splitlines() if line.startswith('Target ')]
