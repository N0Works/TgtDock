#!/bin/sh
# Local server-only builds may omit the bundle. Never expose a partial or mixed build.
set -eu
src=${1:?dist directory}
dest=${2:?empty download directory}
mkdir -p "$dest"
set -- TgtDock-Client-Portable-x64.exe TgtDock-Client-Setup-x64.exe TgtDock-Client-Notices.txt
sums=TgtDock-Client-SHA256SUMS.txt
for file in "$@" "$sums"; do
    if [ -e "$src/$file" ]; then
        for item in "$@" "$sums"; do
            test -s "$src/$item" && test ! -L "$src/$item" || { echo "Invalid bundle: $item" >&2; exit 1; }
            cp "$src/$item" "$dest/$item"
            chmod 644 "$dest/$item"
        done
        cd "$dest"
        sha256sum "$@" | cmp - "$sums"
        exit 0
    fi
done
