#!/bin/sh
set -eu
umask 077
export TGT_IPC_SOCKET=/tmp/tgtdock/control
exec /app/tgtdock
