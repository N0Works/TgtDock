"""Run as root only in the disposable guest created by run.py."""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess as sp
import sys
import time
from urllib.error import URLError
import uuid

import test_support as td

ROOT = Path('/root/td-check')
DATA = ROOT / 'images'
MOUNT = ROOT / 'volume'
PORTAL = '127.0.0.1:3260'
NAME = 'td-kernel-check'
GIB = 2**30


def cmd(*args, **kwargs):
    return sp.run(args, check=True, stdout=sp.PIPE, text=True, timeout=60, **kwargs).stdout.strip()


def guard(identity):
    if not __debug__ or os.geteuid() != 0 or (Path('/etc/tgtdock-test-vm').read_text().strip() != identity):
        raise RuntimeError('Refusing to run outside the test VM')
    dmi = Path('/sys/class/dmi/id')
    machine = uuid.UUID((dmi / 'product_uuid').read_text().strip())
    if (dmi / 'product_name').read_text().strip() != 'VirtualBox' or uuid.UUID(identity).bytes not in (machine.bytes, machine.bytes_le):
        raise RuntimeError('Unexpected VM hardware identity')
    os.umask(0o077)


def until(probe, seconds=25):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = probe()
        if result:
            return result
        time.sleep(.5)
    raise TimeoutError(probe.__name__)


def login(first=False):
    def ready():
        try:
            return td.api('status')
        except (URLError, ConnectionError):
            return None
    assert until(ready, 90)['setup'] == first
    td.api('login', password=td.password, **({'code': td.code} if first else {}))
    assert td.api('dashboard')['portal'] == PORTAL


def server(first=False):
    env = os.environ.copy()
    opts = []
    if first:
        env['SETUP_CODE'] = td.code
        opts = ['-e', 'SETUP_CODE']
    cmd('docker', 'run', '-d', '--name', NAME, '--network=host', '--cap-drop=ALL',
        '--security-opt=no-new-privileges', '--restart=always', '--stop-timeout=60',
        '-v', f'{ROOT}/config:/config', '-v', f'{DATA}:/disks', '-e', 'WEB_IP=127.0.0.1',
        '-e', 'ISCSI_IP=127.0.0.1', *opts, 'tgtdock:linux-local', env=env)
    login(first)
    assert td.api('dashboard')['setup_code_present'] == first


def dashboard():
    data = td.api('dashboard')
    assert data['ready'] and data['portal'] == PORTAL
    return data['disks']


def row():
    disk, = [d for d in dashboard() if d['name'] == 'KernelTest']
    assert disk['ip'] == '127.0.0.1' and re.fullmatch(r'iqn\.2026-01\.local\.tgtdock:[0-9a-f]{32}', disk['target'])
    return disk


def state(value, seconds=25):
    def matches():
        d = row()
        return d if d['state'] == value else None
    return until(matches, seconds)


def node(*args):
    return ['iscsiadm', '-m', 'node', '-T', row()['target'], '-p', PORTAL, '-I', 'default', *args]


def setup():
    ROOT.mkdir(mode=0o700)
    (ROOT / 'admin').write_text(td.password)
    for path in [ROOT / 'config', DATA, MOUNT]:
        path.mkdir(mode=0o700)
        if path != MOUNT:
            os.chown(path, 99, 100)
    assert not list(Path('/sys/class/iscsi_session').glob('session*'))
    client, = re.findall('^InitiatorName=(.+)$', Path('/etc/iscsi/initiatorname.iscsi').read_text(), re.M)
    assert client.startswith('iqn.') and Path('/sys/class/iscsi_transport/tcp').is_dir()
    server(True)
    cmd('docker', 'stop', NAME)
    cmd('docker', 'rm', NAME)
    server()
    for name, iqn, ip in [('KernelTest', client, '127.0.0.1'), ('WrongIQN', client + '-other', '127.0.0.1'),
                          ('WrongIP', client, '127.0.0.2')]:
        td.change('create', name=name, location='default', gib=1, client=iqn, ip=ip, secret=td.secret)
        disk, = [d for d in dashboard() if d['name'] == name]
        td.change('publish', id=disk['id'])
    disk = state('published')
    result = cmd('iscsiadm', '-m', 'discoverydb', '-t', 'sendtargets', '-p', PORTAL, '-I', 'default', '-o', 'new', '--discover')
    assert result.splitlines() == [f"{PORTAL},1 {disk['target']}"], 'Unexpected discovery ACL or portal'
    for other in dashboard():
        if other['name'] in ('WrongIQN', 'WrongIP'):
            td.change('unpublish', id=other['id'])
    print('PASS: enrollment, removal of setup code, IQN and IP discovery isolation', flush=True)
    target = disk['target']
    records = [Path(root) / 'nodes' / target / '127.0.0.1,3260,1/default' for root in ['/etc/iscsi', '/var/lib/iscsi']]
    record, = [f for f in records if f.is_file() and not f.is_symlink()]
    assert record.stat().st_uid == 0 and record.stat().st_mode & 0o077 == 0
    original = record.read_text().splitlines()
    fields = {'node.session.auth.authmethod': 'CHAP', 'node.session.auth.username': disk['user']}
    for secret in [secrets.token_hex(8), td.secret]:
        fields['node.session.auth.password'] = secret
        lines = [l for l in original if l.partition('=')[0].strip() not in fields]
        lines += [f'{key} = {value}' for key, value in fields.items()]
        record.write_text('\n'.join(lines) + '\n')
        if secret != td.secret:
            denied = sp.run(node('--login'), capture_output=True, timeout=45)
            assert denied.returncode == 24 and row()['state'] == 'published', 'Incorrect CHAP was not rejected as expected'
    cmd(*node('--login'))
    state('connected')
    td.change('unpublish', 409, id=disk['id'])
    td.change('grow', 409, id=disk['id'], gib=2)
    td.change('delete', 409, id=disk['id'], confirm=disk['name'])
    print('PASS: private node in', record.parents[3], 'bad CHAP rejected, valid login, active session guards', flush=True)


def device(disk, capacity):
    key = disk['target'].rsplit(':', 1)[1]
    path = Path('/dev/disk/by-path') / f"ip-{PORTAL}-iscsi-{disk['target']}-lun-1"
    until(path.is_block_device)
    cmd('udevadm', 'settle')
    sessions = list(Path('/sys/class/iscsi_session').glob('session*'))
    dev = path.resolve(strict=True)
    bus = (Path('/sys/class/block') / dev.name / 'device').resolve(strict=True)
    serial = cmd('lsblk', '-ndo', 'SERIAL', path)
    if (len(sessions) != 1 or sessions[0].name not in bus.parts
            or (sessions[0] / 'targetname').read_text().strip() != disk['target']
            or not bus.name.endswith(':1') or cmd('lsblk', '-ndo', 'TRAN', path) != 'iscsi'
            or serial != key[:16] or disk['size'] != capacity
            or (DATA / '.tgtdock' / (key + '.raw')).stat().st_size != capacity
            or int(cmd('blockdev', '--getsize64', path)) != capacity
            or cmd('lsblk', '-nro', 'MOUNTPOINTS', path)):
        raise RuntimeError('Refusing unexpected or mounted block device')
    return path


def partition(path):
    part = Path(str(path) + '-part1')
    until(part.is_block_device)
    cmd('udevadm', 'settle')
    if cmd('lsblk', '-ndo', 'PKNAME', part) != path.resolve().name or cmd('lsblk', '-nro', 'MOUNTPOINTS', part):
        raise RuntimeError('Unexpected or busy partition')
    return part


def blank(path):
    # Ignore only the parent GPT's entry, not signatures inside the probed device.
    if cmd('wipefs', '--noheadings', path) or sp.run(['blkid', '-p', '-D', path], capture_output=True).returncode != 2:
        raise RuntimeError('Refusing to overwrite existing signatures')


def disconnect():
    if MOUNT.is_mount():
        cmd('umount', MOUNT)
    disk = state('connected')
    device(disk, disk['size'])
    cmd(*node('--logout'))
    state('published')
    until(lambda: not list(Path('/sys/class/iscsi_session').glob('session*')))
    cmd('udevadm', 'settle')


def digest():
    with (MOUNT / 'keep').open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def verify(saved, capacity):
    disk = state('connected')
    assert disk['target'] == saved['target']
    path = device(disk, capacity)
    part = partition(path)
    assert cmd('blkid', '-s', 'PARTUUID', '-o', 'value', part) == saved['partition']
    assert cmd('blkid', '-s', 'UUID', '-o', 'value', part) == saved['filesystem']
    cmd('mount', '-o', 'nodev,nosuid,noexec', part, MOUNT)
    assert MOUNT.is_mount() and digest() == saved['hash']
    return path


def exercise():
    disk = state('connected')
    path = device(disk, GIB)
    assert disk['allocated'] == 0 and cmd('lsblk', '-nro', 'TYPE', path) == 'disk'
    blank(path)
    cmd('sgdisk', '-n', '1:0:0', '-t', '1:8300', path)
    cmd('partprobe', path)
    test_filesystem(disk)


def test_filesystem(disk):
    path = device(disk, GIB)
    part = partition(path)
    blank(part)
    cmd('cmp', '-n', cmd('blockdev', '--getsize64', part), part, '/dev/zero')
    cmd('mkfs.ext4', '-q', '-E', 'nodiscard,lazy_itable_init=0,lazy_journal_init=0', part)
    cmd('udevadm', 'settle')
    cmd('mount', '-o', 'nodev,nosuid,noexec', part, MOUNT)
    assert MOUNT.is_mount() and cmd('findmnt', '-nro', 'FSTYPE', MOUNT) == 'ext4'
    keep = os.urandom(8 * 2**20)
    (MOUNT / 'keep').write_bytes(keep)
    saved = dict(target=disk['target'], hash=hashlib.sha256(keep).hexdigest(),
                 partition=cmd('blkid', '-s', 'PARTUUID', '-o', 'value', part),
                 filesystem=cmd('blkid', '-s', 'UUID', '-o', 'value', part))
    assert saved['partition'] and saved['filesystem'] and digest() == saved['hash']
    (ROOT / 'expected.json').write_text(json.dumps(saved))
    os.sync()
    cmd('fstrim', MOUNT)
    start = row()['allocated']
    with (MOUNT / 'scratch').open('xb') as f:
        for _ in range(256):
            f.write(os.urandom(2**20))
        f.flush()
        os.fsync(f.fileno())
    os.sync()
    written = row()['allocated']
    (MOUNT / 'scratch').unlink()
    os.sync()
    deleted = row()['allocated']
    cmd('fstrim', MOUNT)
    os.sync()
    trimmed = row()['allocated']
    print('Allocation bytes: baseline, written, deleted, trimmed:', start, written, deleted, trimmed, flush=True)
    assert written - start >= 250 * 2**20 and deleted - trimmed >= 250 * 2**20
    assert digest() == saved['hash']
    disconnect()
    cmd('docker', 'restart', NAME)
    login()
    state('published')
    cmd(*node('--login'))
    verify(saved, GIB)
    print('PASS: GPT, ext4, trim, restart, manual reconnect and 8 MiB SHA-256', flush=True)
    disconnect()
    td.change('unpublish', id=disk['id'])
    td.change('grow', id=disk['id'], gib=2)
    td.change('publish', id=disk['id'])
    cmd(*node('--login'))
    path = verify(saved, 2 * GIB)
    cmd('umount', MOUNT)
    device(state('connected'), 2 * GIB)
    cmd('sgdisk', '-e', path)
    cmd('parted', '-s', path, 'resizepart', '1', '100%')
    cmd('partprobe', path)
    part = partition(path)
    assert int(cmd('blockdev', '--getsize64', part)) > GIB
    cmd('e2fsck', '-pf', part)
    cmd('resize2fs', part)
    verify(saved, 2 * GIB)
    assert os.statvfs(MOUNT).f_blocks * os.statvfs(MOUNT).f_frsize > GIB
    print('PASS: offline 1 to 2 GiB growth, GPT and filesystem UUIDs, ext4 resize and hash', flush=True)
    disconnect()
    cmd(*node('-o', 'update', '-n', 'node.startup', '-v', 'automatic'))
    cmd('systemctl', 'enable', 'open-iscsi.service')
    os.sync()


def after_reboot():
    td.password = (ROOT / 'admin').read_text()
    login()
    state('connected', 100)
    verify(json.loads((ROOT / 'expected.json').read_text()), 2 * GIB)
    print('PASS: automatic login after a new guest boot, manual mount, identity and hash', flush=True)
    disconnect()
    td.change('unpublish', id=row()['id'])
    state('offline')
    cmd('docker', 'stop', NAME)
    print('PASS: clean final logout and unpublish', flush=True)


def main():
    identity, phase = sys.argv[1:]
    guard(identity)
    if phase == 'before':
        setup()
        exercise()
    elif phase == 'after':
        after_reboot()
    else:
        raise ValueError('Unexpected phase')


if __name__ == '__main__':
    main()
