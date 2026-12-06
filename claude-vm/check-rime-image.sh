#!/usr/bin/env bash
# Exercise the deployed Linux guest engine without initializing the shipped profile.
set -euo pipefail
root=$(realpath "${1:?guest filesystem required}")
here=$(dirname "$(realpath "$0")")
profile="$root/root/.local/share/fcitx5/rime"
probe=$(mktemp -d "$root/tmp/haven-rime-check.XXXXXXXX")
trap 'rm -rf -- "$probe"' EXIT

# The shipped image uses the compiled dictionary without its source files.
cp -a -- "$profile/build" "$profile/custom_phrase.txt" "$profile/haven_common.txt" "$probe/"
install -m 644 "$here/../tests/rime-candidates.py" "$probe/probe.py"
guest_probe="/tmp/${probe##*/}"
chroot "$root" /usr/bin/python3 "$guest_probe/probe.py" "$guest_probe" \
    di li chang dong shi de xiang l shagn ccc women --check-common \
    --expect 'di=地,第,低,底' --expect 'li=里,理,力' \
    --expect 'chang=常,长,场' --expect 'dong=动,东,懂' --expect 'shi=是,时,十' \
    --expect 'de=的' --expect 'xiang=想,向,像' --expect 'l=了' \
    --expect 'shagn=上' --expect 'ccc=穿成串' --expect 'women=我们' \
    --expect-second 'di=弟,抵,帝,滴' --expect-second 'li=李,立,历,例' \
    --expect-second 'xiang=响,象,享,乡'
