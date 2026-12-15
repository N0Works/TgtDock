"""Collect the locked target graph, not everything left in BuildKit's Cargo cache."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tomllib


def output(*args):
    return subprocess.check_output(args, text=True).strip()


notices = Path('/notices')
crates = Path('/crates')
notices.mkdir()
crates.mkdir()
version = output('rustc', '-Vv')
host = next(line[6:] for line in version.splitlines() if line.startswith('host: '))
sysroot = Path(output('rustc', '--print', 'sysroot'))
shutil.copy(sysroot / 'share/doc/rust/COPYRIGHT-library.html', notices)
(notices / 'rustc.txt').write_text(version + '\n')
packages = json.loads(output('cargo', 'metadata', '--locked', '--format-version=1',
                             '--filter-platform', host))['packages']
checksums = {(p['name'], p['version']): p['checksum']
             for p in tomllib.loads(Path('Cargo.lock').read_text())['package'] if 'source' in p}
registry = {p['name']: Path(p['manifest_path']).parent for p in packages if p['source']}
with (notices / 'packages.tsv').open('w') as inventory:
    for package in packages:
        if not package['source']:
            continue
        name, release = package['name'], package['version']
        root = Path(package['manifest_path']).parent
        archive = root.parents[2] / 'cache' / root.parent.name / (root.name + '.crate')
        if hashlib.sha256(archive.read_bytes()).hexdigest() != checksums[name, release]:
            raise ValueError(f'Incorrect source checksum: {archive.name}')
        shutil.copy(archive, crates)
        # The impl macro shares its parent project's licenses but omits them from its crate.
        source = registry['asn1-rs'] if root.name == 'asn1-rs-impl-0.2.0' else root
        dest = notices / root.name
        for path in source.rglob('*'):
            if path.is_file() and path.name.lower().startswith((
                    'license', 'licence', 'notice', 'copyright', 'copying', 'unlicense', 'patents')):
                target = dest / path.relative_to(source)
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(path, target)
        if not package['license'] or not dest.exists():
            raise ValueError(f'Review license files for {root.name}')
        print(name, release, package['license'], sep='\t', file=inventory)
