#!/bin/bash
set -eu
root=/run/haven/merged
findmnt -n -M "$root" >/dev/null || { echo 'Haven system image is not mounted' >&2; exit 1; }
cd /
export HOME=/root USER=root LOGNAME=root PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
exec chroot "$root" "$@"
