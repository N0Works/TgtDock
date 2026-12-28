#!/usr/bin/env bash
# Inspect a release pair without running the source image or mounting host storage.
set -euo pipefail
runtime=${1:?runtime image required}
sources=${2:?source image required}
work=$(mktemp -d)
trap 'if [[ -n ${id:-} ]]; then docker rm "$id" >/dev/null; fi; rm -rf "$work"' EXIT
id=$(docker create "$sources" /unused)
docker cp "$id":/. "$work/"
(cd "$work/debian" && sha256sum --quiet -c SHA256SUMS)
for file in Dockerfile Cargo.lock web/package-lock.json client/Cargo.lock client/build.rs client/src/client.rc client/src/icon.ico client/installer.nsi client/package.ps1 docker/tgt.patch docker/td_*.h; do
  cmp "$file" "$work/tgtdock/$file"
done
printf '%s  %s\n' f84ad111ea6f20f36311469b42c4afd913f02fdd842ea2d7f5f1ff31d9da15be "$work/tgtdock/tgt.tar.gz" | sha256sum -c -

test "$(docker image inspect --format '{{.Os}}/{{.Architecture}} {{.Config.User}}' "$runtime")" = 'linux/amd64 99:100'
inspect=(docker run --rm --network=none --cap-drop=ALL --entrypoint sh "$runtime" -ec)
"${inspect[@]}" 'dpkg-query -W -f="\${source:Package}=\${source:Version}\n" | sort -u' | cmp - "$work/debian/packages.txt"
"${inspect[@]}" '
  cd /usr/share/doc/tgtdock
  test -s rust/COPYRIGHT-library.html
  test -s rust/packages.tsv
  for license in GPL-2.0-only React-MIT Public-Sans-OFL-1.1; do test -s "LICENSES/$license.txt"; done
  sha256sum tgt.tar.gz
  dpkg-query -W -f="\${Package}\n" | while read -r name; do test -s "/usr/share/doc/$name/copyright"; done
  test -x /app/tgtdock
  test -x /usr/local/sbin/tgtd
  test -s /app/web/index.html
  cd /app/web/downloads/windows
  sha256sum --quiet -c TgtDock-Client-SHA256SUMS.txt >&2
' | (cd "$work/tgtdock" && sha256sum -c -)
"${inspect[@]}" 'cat /usr/share/doc/tgtdock/rust/packages.tsv' | awk -F '\t' '{print $1 "-" $2 ".crate"}' | LC_ALL=C sort > "$work/expected"
(cd "$work/crates" && printf '%s\n' *.crate | LC_ALL=C sort) | cmp - "$work/expected"
