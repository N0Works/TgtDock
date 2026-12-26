"""Collect license text from the packages selected for the Windows build."""
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parent
metadata = subprocess.check_output([
    'cargo', 'metadata', '--locked', '--format-version=1', '--filter-platform', 'x86_64-pc-windows-msvc'
], cwd=root)
texts = {}
packages = []
for package in json.loads(metadata)['packages']:
    if not package['source']:
        continue
    path = Path(package['manifest_path']).parent
    name = f"{package['name']} {package['version']}"
    packages.append(f"{name}: {package['license'] or package['license_file']}")
    for f in sorted(path.rglob('*')):
        if f.is_file() and f.name.lower().startswith(('license', 'licence', 'notice', 'copyright', 'copying', 'unlicense', 'patents')):
            raw = f.read_bytes()
            if b'\0' not in raw:
                text = raw.decode('utf-8', errors='replace').strip()
                if text:
                    texts.setdefault(text, set()).add(name)
assert texts and any(p.startswith('gpui ') for p in packages)
with (root.parent / 'dist/TgtDock-Client-Notices.txt').open('w', encoding='utf-8', newline='\n') as out:
    print('TgtDock Client', (root.parent / 'LICENSE').read_text(encoding='utf-8'), sep='\n\n', file=out)
    print('Windows Cargo dependency inventory (including build and test packages)', *sorted(packages), sep='\n', file=out)
    for text, names in texts.items():
        print('\n---', ', '.join(sorted(names)), text, sep='\n', file=out)
