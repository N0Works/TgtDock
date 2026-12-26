"""Loopback iSCSI stalls, not physical packet loss. No host network changes."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import datetime, timezone
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import time
from test_support import Wire, api, change, client, code, password, secret, start, stop

assert socket.if_nameindex() == [(1, 'lo')] and os.getuid() != 0
for root in ['/config', '/disks']:
    assert any(line.split()[4] == root and ' - tmpfs ' in line for line in Path('/proc/self/mountinfo').read_text().splitlines())
    assert not [p for p in Path(root).iterdir() if p.name != 'extra']
server = start(True)
api('login', password=password, code=code)
policies = ['inherit'] + api('dashboard')['tcp_allowed']
profiles = [(mode, pulse) for mode in policies for pulse in ('off', 'on')]
cases = [(n, False) for n in (1, 5, 15, 30, 60)] + [(30, True)]


def row(disk):
    return api('dashboard')['disks'][disk-1]


def until(check, limit=5):
    end = time.monotonic() + limit
    while time.monotonic() < end:
        if check():
            return
        time.sleep(.05)
    raise AssertionError('state transition timed out')


def refused(disk, **kwargs):
    try:
        other = Wire(disk, **kwargs)
    except AssertionError as e:
        response = bytes.fromhex(str(e))
        assert response[0] == 0x23 and response[36] in (2, 3)
        return
    other.close()
    raise AssertionError('unexpected login success')


def duplicate(disk, tsih):
    assert tsih
    refused(disk)
    refused(disk, tsih=tsih)
    refused(disk, tsih=tsih, cid=2)


def check_identity(disk):
    target = disk['target']
    assert row(disk['id'])['target'] == target
    listing = subprocess.check_output(['tgtadm', '-m', 'target', '-o', 'show'], timeout=4,
        env=dict(os.environ, TGT_IPC_SOCKET='/tmp/tgtdock/control')).decode()
    block = listing.split(f"Target {disk['id']}: {target}\n")[1].split('\nTarget ')[0]
    assert 'LUN: 1\n' in block and 'SCSI SN: '+target.split(':')[-1][:16]+'\n' in block


def exercise(disk, seconds, late):
    id = disk['id']
    marker = os.urandom(4096)
    candidate = os.urandom(4096)
    with closing(Wire(disk)) as c:
        c.io(data=marker)
        c.io(size=0)
        assert c.io() == marker
        if late:
            # Begin the same 30s interruption with the first probe already outstanding.
            c.sock.settimeout(14)
            while True:
                h, _ = c.receive(c.sock)
                assert h[0] == 0x20
                if h[20:24] != b'\xff'*4:
                    break
            time.sleep(5)
            assert row(id)['link']['state'] == 'idle'
        read = c.send()
        write = c.send(4096, candidate)
        # Hold application traffic both ways with commands outstanding. TCP can still ACK.
        begin = time.monotonic()
        time.sleep(.12)
        before = row(id)['link']
        assert before['state'] == 'active' and datetime.fromisoformat(before['last'].replace('Z', '+00:00')).tzinfo == timezone.utc
        if seconds == 5:
            duplicate(disk, c.tsih)
        if seconds >= 30:
            time.sleep(max(0, begin + (7 if late else 21) - time.monotonic()))
            current = row(id)
            assert current['connected'] and current['link'] == dict(before, state='unresponsive'), current['link']
            duplicate(disk, c.tsih)
            if late:
                assert c.nop(h)  # The second outstanding probe has replaced this tag.
                time.sleep(.1)
                assert row(id)['link'] == current['link']
            change('unpublish', 409, id=id)
        time.sleep(max(0, begin + seconds - time.monotonic()))
        current = row(id)
        if seconds == 60 or late:
            # TGT closes one expired session per worker tick, not all peers at once.
            outcome = 'delayed at resume' if current['connected'] else 'expired'
            if current['connected']:
                assert late and current['link'] == dict(before, state='unresponsive')
                until(lambda: not row(id)['connected'], 12)
            assert row(id)['link'] == dict(before, state='lost')
        else:
            assert current['connected'] and current['link']['last'] == before['last']
            result = dict(c.result() for _ in range(2))
            assert result == {read: marker, write: b''}
            while select.select([c.sock], [], [], .05)[0]:
                h, _ = c.receive(c.sock)
                c.nop(h)
            if seconds >= 15:
                until(lambda: row(id)['link']['last'] > before['last'] and row(id)['link']['state'] == 'idle')
            assert c.io() == marker and c.io(4096) == candidate
            c.io(size=0)
            c.logout()
            outcome = 'survived'
    until(lambda: not row(id)['connected'])
    if seconds == 60:
        refused(disk, password='incorrect-credential')
        assert row(id)['link']['state'] == 'lost'
    with closing(Wire(disk)) as fresh:
        assert fresh.io() == marker
        # Lost completion is not a retry instruction. Observe without issuing another write.
        actual = fresh.io(4096)
        assert actual in (bytes(4096), candidate)
        if outcome == 'survived':
            assert actual == candidate
        check_identity(disk)
        fresh.logout()
    return (seconds, late, outcome, actual == candidate)


jobs = []
for mode, pulse in profiles:
    for seconds, late in cases:
        id = len(jobs) + 1
        change('create', name=f'Link{id}', location='default', ip='127.0.0.1', client=client,
               secret=secret, gib=1, overcommit=True)
        change('tcp_congestion', id=id, mode=mode)
        change('read_pulse', id=id, mode=pulse)
        change('publish', id=id)
        jobs.append((row(id), seconds, late))

first = jobs[0][0]
# Simulate a client process disappearing without logout. Never signal an existing client.
import json
code_client = '''import json,sys,time,test_support as t
row,t.secret=json.load(sys.stdin)
c=t.Wire(row)
print('connected',flush=True)
time.sleep(15)'''
with subprocess.Popen([sys.executable, '-c', code_client], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
    child.stdin.write(json.dumps([first,secret]).encode())
    child.stdin.close()
    assert child.stdout.readline() == b'connected\n'
    refused(first)
    child.kill()
    child.wait(timeout=3)
until(lambda: row(1)['link']['state'] == 'lost')
print('PASS: abrupt initiator exit; same-ISID replacement refused before disconnect')

def switch_loss(disk):
    # Model a broken relay: responses are stranded and the next command never
    # reaches TGT. Closing both ends is a disconnect, not a physical switch trial.
    with closing(Wire(disk)) as c:
        marker = os.urandom(4096)
        c.io(data=marker)
        c.io(size=0)
        assert c.io() == marker
        with closing(c.sock) as upstream:
            c.sock, downstream = socket.socketpair()
            with downstream:
                c.send()
                upstream.sendall(downstream.recv(48, socket.MSG_WAITALL))
                assert select.select([upstream], [], [], 3)[0]
                c.send(8192, os.urandom(4096))
                assert select.select([downstream], [], [], 3)[0]
                refused(disk)
    until(lambda: row(disk['id'])['link']['state'] == 'lost')
    with closing(Wire(disk)) as fresh:
        assert fresh.io() == marker and fresh.io(8192) == bytes(4096)
        fresh.logout()
    print('PASS: simulated relay loss with pending traffic in both directions')


switch_loss(first)
with ThreadPoolExecutor(len(jobs)) as pool:
    futures = [pool.submit(exercise, *job) for job in jobs]
    for i, profile in enumerate(profiles):
        results = [f.result() for f in futures[i*len(cases):(i+1)*len(cases)]]
        print('PASS:', profile, 'seconds/late/outcome/new-data-observed', results)

until(lambda: {'lost', 'logout', 'reconnected'} <= {e['kind'] for e in api('dashboard')['events']['records']})
stop(server)
print('PASS: confirmed communication, reconnect events and identity; no uncertain write retried')
