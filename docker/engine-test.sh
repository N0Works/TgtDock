#!/bin/sh
set -eu
[ "$(id -u)" != 0 ]
grep -Eq '^CapEff:[[:space:]]*0+$' /proc/self/status
work=$(mktemp -d)
export TGT_IPC_SOCKET=$work/control
tgtd -f --iscsi portal=127.0.0.1:3260 &
pid=$!
trap 'kill -KILL "$pid" 2>/dev/null || true' EXIT
adm() { tgtadm --lld iscsi "$@"; }
for i in $(seq 1 30); do adm -m target -o show 2>/dev/null && break; sleep .1; done
target=iqn.2026-01.local.tgtdock:test
client=iqn.1991-05.com.microsoft:test
truncate -s 1G "$work/disk.raw"
adm -m target -o new -t 1 -T "$target"
adm -m logicalunit -o new -t 1 -l 1 -b "$work/disk.raw"
adm -m logicalunit -o update -t 1 -l 1 -P scsi_sn=test,scsi_id=test,thin_provisioning=1
printf '%s' disposable12345 | adm -m account -o new -u test -p -
adm -m account -o bind -t 1 -u test
adm -m target -o bind -t 1 -Q "$client"
list() { iscsi-ls -i "$1" iscsi://127.0.0.1; }
if list "$client" | grep -F "$target"; then exit 1; fi
adm -m target -o bind -t 1 -I 127.0.0.1
if list "$client-other" | grep -F "$target"; then exit 1; fi
list "$client" | grep -F "$target"
export LIBISCSI_CHAP_USERNAME=test LIBISCSI_CHAP_PASSWORD=disposable12345
iscsi-readcapacity16 -i "$client" "iscsi://127.0.0.1/$target/1"
adm -m target -o delete -t 1
test -f "$work/disk.raw"
adm -m system -o delete
wait "$pid"
trap - EXIT
