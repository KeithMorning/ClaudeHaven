use super::{guest_path, output_text, run_wsl, run_wsl_bounded, wsl2_probe_error};
use crate::bootstrap::state::wsl_list_reports_no_distributions;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

const DISTRO: &str = "claude-haven-split";
const BOOTSTRAP: &str = "windows/bootstrap.tar.gz";
const BOOT: &str = "windows/boot.sh";
const SYSTEM: &str = "windows/system.squashfs";
const MANIFEST: &str = "windows/image.json";
const EXEC: &str = "/bin/haven-exec";

pub(crate) fn active_wsl_distro() -> &'static str {
    DISTRO
}

pub(crate) fn disk_dir(app_data: &Path) -> PathBuf {
    app_data.join("runtime-split")
}

pub(crate) fn resources_ready(root: &Path) -> bool {
    [BOOTSTRAP, BOOT, SYSTEM, MANIFEST]
        .iter()
        .all(|name| root.join(name).is_file())
}

#[derive(Deserialize)]
struct ImageManifest {
    image_id: String,
    bootstrap_id: String,
    data_format: u32,
    readable_data_formats: Vec<u32>,
}

impl ImageManifest {
    fn read(root: &Path) -> Result<Self, String> {
        let bytes =
            fs::read(root.join(MANIFEST)).map_err(|e| format!("无法读取 Windows 镜像清单：{e}"))?;
        let manifest: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("Windows 镜像清单无效：{e}"))?;
        let valid_hash = |hash: &str| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        };
        if !valid_hash(&manifest.image_id)
            || !valid_hash(&manifest.bootstrap_id)
            || manifest.data_format == 0
            || manifest.readable_data_formats.contains(&0)
            || !manifest
                .readable_data_formats
                .contains(&manifest.data_format)
        {
            return Err("Windows 镜像清单的版本或校验值无效。".into());
        }
        Ok(manifest)
    }
}

pub(crate) fn registrations() -> Result<Vec<crate::bootstrap::state::WslDistro>, String> {
    let list = run_wsl(&["--list", "--verbose"])?;
    let text = output_text(&list);
    if list.status.success() {
        Ok(crate::bootstrap::state::parse_distro_list(&text))
    } else if wsl_list_reports_no_distributions(&text) {
        Ok(Vec::new())
    } else {
        Err(wsl2_probe_error("无法确认 WSL 发行版状态", &list))
    }
}

pub(crate) fn ensure_distro(resources: &Path, data: &Path) -> Result<(), String> {
    if let Some(distro) = registrations()?
        .into_iter()
        .find(|distro| distro.name.eq_ignore_ascii_case(DISTRO))
    {
        if distro.wsl_version != Some(2) || !data.join("ext4.vhdx").is_file() {
            return Err(
                "发现同名 WSL 发行版，但无法确认它是 Claude Haven 的 WSL 2 数据盘。".into(),
            );
        }
    } else {
        let manifest = ImageManifest::read(resources)?;
        let bootstrap = resources.join(BOOTSTRAP);
        let mut file = File::open(&bootstrap).map_err(|e| format!("无法读取 WSL 引导镜像：{e}"))?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash).map_err(|e| format!("无法校验 WSL 引导镜像：{e}"))?;
        if format!("{:x}", hash.finalize()) != manifest.bootstrap_id {
            return Err("WSL 引导镜像校验失败，请重新安装。".into());
        }
        fs::create_dir_all(data).map_err(|e| format!("无法创建数据盘目录：{e}"))?;
        if data.read_dir().map_err(|e| e.to_string())?.next().is_some() {
            return Err("新 WSL 发行版尚未注册，但数据盘目录已有文件。已保留这些文件。".into());
        }
        let dir = data.to_str().ok_or("数据盘路径无效。")?;
        let archive = bootstrap.to_str().ok_or("引导镜像路径无效。")?;
        let result = run_wsl(&["--import", DISTRO, dir, archive, "--version", "2"])?;
        if !result.status.success() {
            return Err(wsl2_probe_error("初始化 WSL 数据盘失败", &result));
        }
    }
    let result = run_wsl(&[
        "-d",
        DISTRO,
        "-u",
        "root",
        "--exec",
        "/bin/bash",
        "-c",
        "test -x /bin/haven-boot && test -x /bin/haven-exec",
    ])?;
    if !result.status.success() {
        return Err(wsl2_probe_error("无法启动 WSL 数据盘的引导环境", &result));
    }
    Ok(())
}

pub(crate) fn mount_image(resources: &Path) -> Result<(), String> {
    let manifest = ImageManifest::read(resources)?;
    let image = guest_path(&resources.join(SYSTEM))?;
    let boot = guest_path(&resources.join(BOOT))?;
    let write_format = manifest.data_format.to_string();
    let readable_formats: Vec<_> = manifest
        .readable_data_formats
        .iter()
        .map(u32::to_string)
        .collect();
    let mut args = vec![
        "-d",
        DISTRO,
        "-u",
        "root",
        "--exec",
        "/bin/bash",
        &boot,
        &image,
        &manifest.image_id,
        &write_format,
    ];
    args.extend(readable_formats.iter().map(String::as_str));
    let result = run_wsl_bounded(&args, Duration::from_secs(30))?;
    if !result.status.success() {
        let detail = output_text(&result);
        if let Some(found) = detail
            .lines()
            .find_map(|line| line.trim().strip_prefix("HAVEN_DATA_UNSUPPORTED:"))
        {
            return Err(format!("当前安装包无法读取数据格式 {found}（支持 {}）。已保留原数据盘，请使用支持该格式的版本。", readable_formats.join("、")));
        }
        return Err(wsl2_probe_error("挂载 Windows 系统镜像失败", &result));
    }
    Ok(())
}

pub(crate) fn guest_args<'a>(command: &'a [&'a str]) -> Vec<&'a str> {
    let mut args = vec!["-d", DISTRO, "-u", "root", "--exec", EXEC];
    args.extend_from_slice(command);
    args
}

pub(crate) fn image_is_mounted() -> Result<bool, String> {
    let result = run_wsl_bounded(
        &[
            "-d",
            DISTRO,
            "-u",
            "root",
            "--exec",
            "/bin/findmnt",
            "-n",
            "-M",
            "/run/haven/merged",
        ],
        Duration::from_secs(4),
    )?;
    Ok(result.status.success())
}

pub(crate) fn verify_mounted_image(resources: &Path) -> Result<(), String> {
    let expected = ImageManifest::read(resources)?.image_id;
    let result = run_wsl_bounded(
        &[
            "-d",
            DISTRO,
            "-u",
            "root",
            "--exec",
            "/bin/cat",
            "/run/haven/image-id",
        ],
        Duration::from_secs(4),
    )?;
    let actual = crate::bootstrap::decode_windows_output(&result.stdout);
    if !result.status.success() || actual.trim() != expected {
        return Err(
            "正在运行的系统镜像与当前安装包不同。请先停止环境，再启动以加载新镜像。".into(),
        );
    }
    Ok(())
}
