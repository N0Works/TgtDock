"""Loopback helpers for the isolated api-test image."""
import json
import os
from pathlib import Path
import secrets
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


def targets(proc):
    ipc, = [v.split(b'=',1)[1] for v in Path(f'/proc/{proc.pid}/environ').read_bytes().split(b'\0')
            if v.startswith(b'TGT_IPC_SOCKET=')]
    listing = subprocess.check_output(['tgtadm','-m','target','-o','show'],
                                      env=dict(os.environ, TGT_IPC_SOCKET=ipc.decode()), timeout=5)
    assert not listing or listing.startswith(b'Target ')
    return [line.split(': ',1)[1] for line in listing.decode().splitlines() if line.startswith('Target ')]
