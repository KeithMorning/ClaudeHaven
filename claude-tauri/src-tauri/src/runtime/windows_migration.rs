use super::{guest_script, output_text, run_wsl, windows_storage, wsl_exe_path};
use std::fs::{self, File, OpenOptions};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ORIGINAL: &str = "claude-vm";
const INTERMEDIATE: &str = "claude-haven-v2";
const RETIRED: &str = "windows-legacy-retired";
const MOUNTED_IMPORT: &str = "test -f /var/lib/haven-data/legacy-verified";

const ARCHIVE_USER_DATA: &str = r#"
set -euo pipefail
cd /
{
    for home in root home/*; do
        [ -d "$home" ] && [ ! -L "$home" ] || continue
        for entry in "$home"/*; do
            if [ -f "$entry" ] || [ -d "$entry" ] || [ -L "$entry" ]; then
                printf '%s\0' "$entry"
            fi
        done
    done
    if [ -d root/.claude/projects ]; then
        find root/.claude/projects -xdev -type f -name '*.jsonl' -print0
    fi
    for entry in root/.claude/history.jsonl root/.config/google-chrome/Default/Bookmarks \
        root/.config/google-chrome/Profile\ */Bookmarks; do
        if [ -f "$entry" ] && [ ! -L "$entry" ]; then
            printf '%s\0' "$entry"
        fi
    done
    for rime in root/.local/share/fcitx5/rime root/.config/ibus/rime; do
        for entry in "$rime"/*.userdb "$rime"/*.userdb.txt "$rime"/custom_phrase.txt; do
            if [ ! -L "$entry" ] && { [ -f "$entry" ] || [ -d "$entry" ]; }; then
                printf '%s\0' "$entry"
            fi
        done
    done
} | /usr/bin/tar --create --file=- --one-file-system --null --files-from=- \
    --transform='flags=rh;s,^root/\([^.]\),root/Documents/Previous environment/root/\1,;s,^home/,root/Documents/Previous environment/home/,'
"#;

const REGISTER_RESTORED_PROFILES: &str = r#"
import json
from pathlib import Path
import re

data = Path('/var/lib/haven-data/root')
chrome = data / '.config/google-chrome'
extra_profiles = [
    bookmarks.parent.name
    for bookmarks in sorted(chrome.glob('Profile */Bookmarks'))
    if re.fullmatch(r'Profile [1-9][0-9]*', bookmarks.parent.name)
]
if extra_profiles:
    local_state = chrome / 'Local State'
    state = json.loads(local_state.read_text()) if local_state.is_file() else {}
    profile = state.setdefault('profile', {})
    entries = profile.setdefault('info_cache', {})
    for name in extra_profiles:
        entries.setdefault(name, {'name': name, 'is_using_default_name': True})
    profile['profiles_created'] = max(
        profile.get('profiles_created', 0), *(int(name.split()[1]) for name in extra_profiles)
    )
    local_state.write_text(json.dumps(state))

"#;

fn checked_wsl(args: &[&str], failure: &str) -> Result<(), String> {
    let output = run_wsl(args)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{failure}：{}", output_text(&output)))
    }
}

fn transfer(distro: &str, arguments: &[&str], input: Stdio, output: Stdio) -> Result<(), String> {
    let result = Command::new(wsl_exe_path())
        .args(["-d", distro, "-u", "root", "--exec"])
        .args(arguments)
        .stdin(input)
        .stdout(output)
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("无法复制 WSL 用户资料：{e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!("复制 WSL 用户资料失败：{}", output_text(&result)))
    }
}

struct TemporaryArchive(PathBuf);

impl Drop for TemporaryArchive {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct LegacyDisk {
    distro: &'static str,
    path: PathBuf,
    registered: bool,
}

fn legacy_source(app_data: &Path) -> Result<Option<LegacyDisk>, String> {
    if app_data.join(RETIRED).is_file() {
        return Ok(None);
    }
    let registered = windows_storage::registrations()?;
    let migrated = app_data.join("windows-migration-complete").is_file();
    let candidates = if migrated {
        [(INTERMEDIATE, "runtime-v2"), (ORIGINAL, "runtime")]
    } else {
        [(ORIGINAL, "runtime"), (INTERMEDIATE, "runtime-v2")]
    };
    for (name, dir) in candidates {
        if registered
            .iter()
            .any(|distro| distro.name.eq_ignore_ascii_case(name))
        {
            let path = app_data.join(dir).join("ext4.vhdx");
            if !path.is_file() {
                return Err(
                    "发现同名旧 WSL 环境，但找不到 Claude Haven 的旧数据盘。请核对该发行版的位置。"
                        .into(),
                );
            }
            return Ok(Some(LegacyDisk {
                distro: name,
                path,
                registered: true,
            }));
        }
    }
    for (name, dir) in candidates {
        let path = app_data.join(dir).join("ext4.vhdx");
        if path.is_file() {
            return Ok(Some(LegacyDisk {
                distro: name,
                path,
                registered: false,
            }));
        }
    }
    Ok(None)
}

pub(crate) fn pending(app_data: &Path) -> Result<bool, String> {
    Ok(legacy_source(app_data)?.is_some())
}

pub(crate) fn require_import(app_data: &Path) -> Result<(), String> {
    if pending(app_data)? {
        let staged = windows_storage::disk_dir(app_data)
            .join("ext4.vhdx")
            .is_file()
            && run_wsl(&[
                "-d",
                windows_storage::active_wsl_distro(),
                "-u",
                "root",
                "--exec",
                "/bin/bash",
                "-c",
                "test -f /var/lib/haven/data/legacy-verified",
            ])?
            .status
            .success();
        if !staged {
            return Err("WSL_IMAGE_MIGRATION_REQUIRED".into());
        }
    }
    Ok(())
}

pub(crate) fn complete(app_data: &Path) -> Result<(), String> {
    if guest_script(MOUNTED_IMPORT).is_ok() {
        retire(app_data)?;
    }
    Ok(())
}

pub(crate) fn retire(app_data: &Path) -> Result<(), String> {
    fs::create_dir_all(app_data).map_err(|e| format!("无法创建用户数据目录：{e}"))?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(app_data.join(RETIRED))
        .and_then(|file| file.sync_all())
        .map_err(|e| format!("无法保存新版环境状态：{e}"))
}

const STOP_LEGACY: &str = r#"
set -euo pipefail
if [ -s /run/claude-vm/net-guard.pid ]; then
    p=$(cat /run/claude-vm/net-guard.pid)
    case $p in *[!0-9]*|'') exit 1;; esac
    if kill -0 "$p" 2>/dev/null; then
        tr '\0' ' ' < /proc/"$p"/cmdline | grep -q 'net-guard.sh'
        kill "$p"
    fi
fi
if [ -e /run/claude-vm/net-guard.orig ] || [ -e /run/claude-vm/tun-ready ]; then
    python3 /opt/scripts/net-guard.py unlock | python3 -c 'import json,sys; sys.exit(0 if json.load(sys.stdin).get("ok") is True else 1)'
fi
"#;

const INSTALL_DATA: &str = r#"
set -euo pipefail
umask 077
state=/var/lib/haven
mkdir -p "$state"
if [ -f "$state/data/legacy-imported" ]; then exit 0; fi
if [ -d "$state/data" ]; then
    # A first run may have initialized an empty data directory. Preflight
    # detects legacy before boot, so any existing data here must be preserved.
    echo 'The destination already contains an independent data disk' >&2
    exit 1
fi
stage=$(mktemp -d "$state/import.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
/bin/tar --extract --file=- --directory="$stage" --numeric-owner --no-overwrite-dir
old=$stage/root/.config/ibus/rime
new=$stage/root/.local/share/fcitx5/rime
mkdir -p "$new"
for path in "$old"/*; do
    [ -e "$path" ] && [ ! -L "$path" ] || continue
    target=$new/${path##*/}
    if [ ! -e "$target" ]; then
        cp -a "$path" "$target"
    elif [ -d "$path" ] && [ -d "$target" ]; then
        shopt -s dotglob nullglob
        entries=("$target"/*)
        shopt -u dotglob nullglob
        if (( ${#entries[@]} == 0 )); then cp -a "$path/." "$target"; fi
    fi
done
printf '1\n' > "$stage/format"
touch "$stage/legacy-imported"
sync
mv -- "$stage" "$state/data"
sync
"#;

pub(crate) fn migrate(
    app_data: &Path,
    resources: &Path,
    progress: impl Fn(&str),
) -> Result<(), String> {
    let legacy = legacy_source(app_data)?.ok_or("未找到可迁移的旧环境。")?;
    let source = legacy.distro;
    let target = windows_storage::active_wsl_distro();
    let disk = windows_storage::disk_dir(app_data);
    windows_storage::ensure_distro(resources, &disk)?;
    let staged = run_wsl(&[
        "-d",
        target,
        "-u",
        "root",
        "--exec",
        "/bin/bash",
        "-c",
        "test -f /var/lib/haven/data/legacy-imported",
    ])?;
    if !staged.status.success() {
        if !legacy.registered {
            progress("正在恢复旧盘的 WSL 注册…");
            let path = legacy.path.to_str().ok_or("旧数据盘路径无效。")?;
            checked_wsl(
                &["--import-in-place", source, path],
                "无法恢复旧盘的 WSL 注册",
            )?;
        }
        progress("正在停止旧会话并读取用户资料…");
        checked_wsl(
            &[
                "-d",
                source,
                "-u",
                "root",
                "--exec",
                "/bin/bash",
                "-c",
                STOP_LEGACY,
            ],
            "无法安全停止旧网络守卫",
        )?;
        checked_wsl(&["--terminate", source], "无法停止旧环境")?;
        let directory = app_data.join("windows-migration");
        fs::create_dir_all(&directory).map_err(|e| format!("无法创建资料迁移目录：{e}"))?;
        let archive = TemporaryArchive(directory.join("user-data.tar"));
        let destination =
            File::create(&archive.0).map_err(|e| format!("无法建立资料暂存文件：{e}"))?;
        let exported = transfer(
            source,
            &["/bin/bash", "-c", ARCHIVE_USER_DATA],
            Stdio::null(),
            destination.into(),
        );
        let stopped = checked_wsl(&["--terminate", source], "无法关闭旧数据读取会话");
        exported?;
        stopped?;
        progress("正在把资料导入独立数据盘…");
        let input = File::open(&archive.0).map_err(|e| format!("无法读取资料暂存文件：{e}"))?;
        transfer(
            target,
            &["/bin/bash", "-c", INSTALL_DATA],
            input.into(),
            Stdio::null(),
        )?;
    }
    progress("正在验证系统镜像和已导入资料…");
    windows_storage::mount_image(resources)?;
    transfer(
        target,
        &[
            "/bin/haven-exec",
            "/usr/bin/python3",
            "-c",
            REGISTER_RESTORED_PROFILES,
        ],
        Stdio::null(),
        Stdio::null(),
    )?;
    checked_wsl(
        &[
            "-d",
            target,
            "-u",
            "root",
            "--exec",
            "/bin/bash",
            "-c",
            "touch /var/lib/haven/data/legacy-verified && sync",
        ],
        "无法保存迁移验证状态",
    )?;
    checked_wsl(&["--terminate", target], "无法关闭迁移验证会话")
}
