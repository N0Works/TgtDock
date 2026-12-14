"""Windows host: disposable Debian 13 kernel-initiator check. No existing VM is used."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import socket
import subprocess as sp
import tarfile
import tempfile
import time
import uuid

HERE = Path(__file__).resolve().parent
VBOX = Path(os.environ['ProgramFiles']) / 'Oracle/VirtualBox/VBoxManage.exe'
IMAGE = 'tgtdock:linux-local'
BUILD = '20261209-2687'
ARCHIVE = f'debian-13-generic-amd64-{BUILD}.tar.xz'
SHA512 = ('f22022cef3b4f1d10ccbb4930833bf59413145a4a4b06ef0fdbafbd74d5fc651'
          '71f6d4e4811cc5be414711f54dad883b773185f51e3eea14815870b217684625')


def run(*args, **kwargs):
    return sp.run(args, check=True, **kwargs)


def vbox(*args):
    return run(VBOX, *args, stdout=sp.PIPE, timeout=150).stdout.decode('utf8')


def prepare(work):
    archive = work / ARCHIVE
    run('curl.exe', '-fsSL', '--proto', '=https', '--retry', '2', '--max-time', '240',
        '-o', archive, f'https://cloud.debian.org/images/cloud/trixie/{BUILD}/{ARCHIVE}')
    with archive.open('rb') as f:
        if hashlib.file_digest(f, 'sha512').hexdigest() != SHA512:
            raise RuntimeError('Debian archive checksum mismatch')
    run('tar.exe', '-xf', archive, 'disk.raw', cwd=work)


class VM:
    def __init__(self, work, identity, port):
        self.work = work
        self.id = str(uuid.UUID(identity))
        self.name = 'TgtDock-test-' + self.id
        self.ssh = ['ssh.exe', '-F', 'none', '-i', str(work / 'key'), '-p', str(port),
                    '-o', 'IdentitiesOnly=yes', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=3',
                    '-o', 'StrictHostKeyChecking=accept-new', '-o', 'UserKnownHostsFile=known_hosts',
                    '-o', 'LogLevel=ERROR', 'debian@127.0.0.1']
        self.port = port
        self.registered = False

    def create(self):
        root = self.work
        run('ssh-keygen.exe', '-q', '-t', 'ed25519', '-N', '', '-C', self.name, '-f', 'key', cwd=root)
        pubkey = (root / 'key.pub').read_text().strip()
        (root / 'meta-data').write_text(f'instance-id: {self.id}\nlocal-hostname: td-check\n', newline='\n')
        (root / 'user-data').write_text(f'''#cloud-config
ssh_pwauth: false
ssh_authorized_keys:
  - {pubkey}
write_files:
  - path: /etc/tgtdock-test-vm
    content: "{self.id}"
''', newline='\n')
        run('tar.exe', '--format', 'iso9660', '--options', 'iso9660:volume-id=CIDATA',
            '-cf', 'seed.iso', 'meta-data', 'user-data', cwd=root)
        disk = root / 'test.vdi'
        vbox('convertfromraw', root / 'disk.raw', disk, '--format', 'VDI')
        vbox('modifymedium', 'disk', disk, '--resize', '12288')
        vbox('createvm', '--name', self.name, '--ostype', 'Debian13_64', '--uuid', self.id,
             '--basefolder', root, '--register')
        self.registered = True
        vbox('modifyvm', self.id, '--cpus', '2', '--memory', '2048', '--ioapic', 'on',
             '--nic1', 'nat', '--nat-localhostreachable1', 'off', '--nat-pf1',
             f'ssh,tcp,127.0.0.1,{self.port},,22', '--boot1', 'disk', '--boot2', 'none',
             '--uart1', '0x3F8', '4', '--uart-mode1', 'file', root / 'serial.log')
        vbox('storagectl', self.id, '--name', 'SATA', '--add', 'sata', '--controller', 'IntelAhci')
        for port, kind, path in [(0, 'hdd', disk), (1, 'dvddrive', root / 'seed.iso')]:
            vbox('storageattach', self.id, '--storagectl', 'SATA', '--port', str(port),
                 '--device', '0', '--type', kind, '--medium', path)
        vbox('startvm', self.id, '--type', 'headless')

    def remote(self, command, **kwargs):
        return run(*self.ssh, command, cwd=self.work, **kwargs)

    def ready(self, previous=''):
        deadline = time.monotonic() + 180
        while time.monotonic() < deadline:
            r = sp.run([*self.ssh, 'cat /etc/tgtdock-test-vm; echo; cat /proc/sys/kernel/random/boot_id'],
                       cwd=self.work, capture_output=True, timeout=10)
            lines = r.stdout.decode().split()
            if r.returncode == 0 and len(lines) == 2 and lines[0] == self.id and lines[1] != previous:
                self.remote('sudo -n cloud-init status --wait && test -e /sys/class/dmi/id/product_name', timeout=120)
                return lines[1]
            time.sleep(3)
        raise RuntimeError('Disposable guest did not boot with the expected identity')

    def install(self):
        self.remote('sudo -n apt-get -q update && sudo -n env DEBIAN_FRONTEND=noninteractive '
                    'apt-get -qy --no-install-recommends install docker.io docker-cli open-iscsi iproute2 '
                    'parted gdisk e2fsprogs udev && sudo -n modprobe iscsi_tcp && sudo -n systemctl start docker iscsid',
                    timeout=420)
        with (self.work / 'runtime.tar').open('rb') as image:
            self.remote('sudo -n docker load', stdin=image, timeout=180)
        self.verify_image()

    def verify_image(self):
        # Docker Desktop reports the multi-platform index; Debian may report the image config.
        with tarfile.open(self.work / 'runtime.tar') as archive:
            config, = [entry['Config'] for entry in json.load(archive.extractfile('manifest.json'))
                       if IMAGE in (entry['RepoTags'] or [])]
            expected = json.load(archive.extractfile(config))['rootfs']['diff_ids']
        actual = self.remote('sudo -n docker inspect --type image -f \'{{json .RootFS.Layers}}\' ' + IMAGE,
                             stdout=sp.PIPE, timeout=15)
        if json.loads(actual.stdout) != expected:
            raise RuntimeError('Guest image layers differ from the local export')

    def upload(self):
        for path in [HERE / 'guest.py', HERE.parents[1] / 'docker/test_support.py']:
            self.remote(f'sudo -n tee /root/{path.name} >/dev/null', input=path.read_bytes(), timeout=15)

    def remove(self):
        if self.work.resolve().parent != Path(tempfile.gettempdir()).resolve() or not self.work.name.startswith('td-guest-'):
            raise RuntimeError('Unexpected temporary directory')
        if self.registered:
            info = vbox('showvminfo', self.id, '--machinereadable').splitlines()
            config = self.work / self.name / (self.name + '.vbox')
            if f'name="{self.name}"' not in info or 'CfgFile=' + json.dumps(str(config), ensure_ascii=False) not in info:
                raise RuntimeError('Refusing to remove a VM outside this run')
            if 'VMState="running"' in info:
                vbox('controlvm', self.id, 'poweroff')
            # Delete only our temporary tree, never arbitrary media attached to VirtualBox.
            vbox('unregistervm', self.id)
            self.registered = False
        # VBoxHeadless may hold VBoxHardening.log briefly after unregistervm returns.
        deadline = time.monotonic() + 15
        while True:
            try:
                shutil.rmtree(self.work)
                break
            except PermissionError as error:
                if error.winerror != 32 or time.monotonic() >= deadline:
                    raise
                time.sleep(.25)
        print('Removed disposable VM and workspace', flush=True)


def main():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    vm = VM(Path(tempfile.mkdtemp(prefix='td-guest-')), str(uuid.uuid4()), port)
    print(vm.name, vm.work, flush=True)
    try:
        run('docker.exe', '--context', 'desktop-linux', 'save', '-o', vm.work / 'runtime.tar', IMAGE)
        prepare(vm.work)
        vm.create()
        boot = vm.ready()
        vm.install()
        vm.upload()
        vm.remote(f'sudo -n python3 /root/guest.py {vm.id} before', timeout=300)
        vm.remote('sudo -n systemctl reboot --no-block', timeout=15)
        vm.ready(boot)
        vm.remote(f'sudo -n python3 /root/guest.py {vm.id} after', timeout=230)
    finally:
        vm.remove()


if __name__ == '__main__':
    main()
