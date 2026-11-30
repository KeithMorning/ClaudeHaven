#!/bin/bash
set -euo pipefail
umask 077

image=$1
image_id=$2
write_format=$3
shift 3
readable_formats=("$@")
[[ $image_id =~ ^[0-9a-f]{64}$ && $write_format =~ ^[1-9][0-9]*$ && -f $image ]]

boot=/run/haven
state=/var/lib/haven
data=$state/data
layer=$state/system/$image_id
lower=$boot/lower
root=$boot/merged
mkdir -p "$boot" "$state"
exec 9>"$boot/lock"
flock -x 9

if findmnt -n -M "$root" >/dev/null; then
    [[ $(cat "$boot/image-id") == "$image_id" ]] || { echo 'Stop Haven before replacing the mounted image' >&2; exit 1; }
    exit 0
fi

if [[ -f $data/format ]]; then
    current=$(cat "$data/format")
    compatible=false
    for format in "${readable_formats[@]}"; do [[ $current != "$format" ]] || compatible=true; done
    if ! $compatible; then
        printf 'HAVEN_DATA_UNSUPPORTED:%s\n' "$current" >&2
        exit 1
    fi
elif [[ -e $data ]]; then
    echo 'HAVEN_DATA_UNSUPPORTED:unknown' >&2
    exit 1
else
    mkdir -p "$state/new-data"
    printf '%s\n' "$write_format" > "$state/new-data/format"
    mv -- "$state/new-data" "$data"
fi

mkdir -p "$layer/upper" "$layer/work" "$lower" "$root"
mount -t squashfs -o loop,ro "$image" "$lower"
cleanup() {
    trap - EXIT
    umount -R "$root" 2>/dev/null || true
    umount "$lower" 2>/dev/null || true
}
trap cleanup EXIT
mount -t overlay overlay -o "lowerdir=$lower,upperdir=$layer/upper,workdir=$layer/work,index=off" "$root"

for dir in dev proc sys mnt; do
    mount --rbind "/$dir" "$root/$dir"
    mount --make-rslave "$root/$dir"
done
mount -t tmpfs -o mode=755 tmpfs "$root/run"
mount -t tmpfs -o mode=1777 tmpfs "$root/tmp"
if [[ -d /run/WSL ]]; then
    mkdir -p "$root/run/WSL"
    mount --bind /run/WSL "$root/run/WSL"
fi
touch "$root/init"
mount --bind /init "$root/init"

# Seed DNS from this WSL session before the existing network guard takes over.
rm -f "$root/etc/resolv.conf"
cp -L /etc/resolv.conf "$root/etc/resolv.conf"

for dir in root/Documents root/.claude root/.config/google-chrome; do
    mkdir -p "$data/$dir" "$root/$dir"
    mount --bind "$data/$dir" "$root/$dir"
done
mkdir -p "$root/var/lib/haven-data"
mount --bind "$data" "$root/var/lib/haven-data"

# Keep the user database in ext4 and take the schema and compiled dictionaries
# from the current system image. Rime updates these database directories in place.
rime=root/.local/share/fcitx5/rime
mkdir -p "$data/$rime" "$root/$rime"
shopt -s nullglob
mkdir -p "$data/$rime/wanxiang_pure.userdb" "$data/$rime/luna_pinyin.userdb"
for path in "$data/$rime/"*.userdb "$data/$rime/"*.userdb.txt "$data/$rime/custom_phrase.txt"; do
    name=${path##*/}
    if [[ $name == *.userdb ]]; then
        mkdir -p "$data/$rime/$name" "$root/$rime/$name"
    else
        if [[ ! -e $data/$rime/$name ]]; then
            if [[ -f $root/$rime/$name ]]; then
                cp "$root/$rime/$name" "$data/$rime/$name"
            else
                touch "$data/$rime/$name"
            fi
        fi
        touch "$root/$rime/$name"
    fi
    mount --bind "$data/$rime/$name" "$root/$rime/$name"
done
printf '%s\n' "$image_id" > "$boot/image-id"
trap - EXIT
