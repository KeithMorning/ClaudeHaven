# 开发指南

本文面向希望从源码运行、修改或打包 Claude Haven 的开发者。普通用户请从仓库首页的[开始使用](../README.md#get-started)开始，也可以切换到[简体中文指南](../README.zh-CN.md#开始使用)。

## Windows x64 开发

需要 Windows x64、Node.js、Rust MSVC 工具链、C++ Build Tools、WebView2 和 WSL 2。开发时需要用下方镜像构建脚本生成 Windows 运行时资源。这些产物不提交到 Git。

```powershell
git clone https://github.com/KeithMorning/ClaudeVM.git
cd ClaudeVM\claude-tauri
npm install
```

确认 `claude-tauri\runtime\windows\` 中有 `bootstrap.tar.gz`、`system.squashfs`、`boot.sh` 和 `image.json`，然后启动开发版：

```powershell
npm run dev
```

构建 Windows 安装包：

```powershell
npm run build
```

程序会保留已有的 `claude-vm` WSL 发行版，并在工作台提供一次性迁移。安装新版前请先从托盘退出，让运行时释放系统镜像。

## macOS Intel 与 Apple Silicon 开发

Mac 构建要求 Intel 或 Apple Silicon 和 macOS 13+，以及 Node.js 22、Rust stable 和 Xcode Command Line Tools。首次构建还要准备与 Mac 芯片匹配的 Linux 镜像。完整的工具安装、镜像构建、运行和打包步骤见 [macOS 开发工具链](macos-development.md)。

基本开发命令：

```bash
cd claude-tauri
nvm use
npm ci
npm run dev
```

构建 `.app`：

```bash
npm run build
```

制作带有 Applications 快捷方式的 DMG：

```bash
npm run package:macos
```

## 构建 Linux 运行时镜像

日常开发和运行不需要 Docker。只有从源码构建 Windows / WSL 使用的 Linux 运行时镜像时，才需要在 Linux 或 WSL 环境中准备 Docker：

```bash
bash claude-vm/build-rootfs.sh
sudo apt-get install -y squashfs-tools busybox
sudo bash claude-vm/windows/build-image.sh claude-tauri/runtime/rootfs.tar.gz claude-tauri/runtime/windows
```

Windows 安装包携带 SquashFS、引导归档和镜像清单。`rootfs.tar.gz` 是构建中间产物。压缩镜像前会校验 RootFS 的版本、桌面脚本与配置、GTK/VTE 和 JetBrains Mono。修改镜像依赖或桌面资源后，请重新执行两步镜像构建再打包。Mac 使用与宿主芯片匹配的独立镜像，生成方式见 [macOS 开发工具链](macos-development.md)。

## 项目目录

| 路径 | 内容 |
| --- | --- |
| `claude-tauri/` | Tauri 桌面程序、界面和运行时同步脚本 |
| `claude-vm/vm/` | Linux 桌面、网络保护脚本和资源 |
| `claude-vm/macos/` | Intel 和 Apple Silicon Linux 系统镜像构建脚本 |
| `tests/` | 项目测试 |
| `docs/` | 开发工具链和验证记录 |

运行时镜像等较大的构建产物由 Git 忽略，不要提交到源码仓库。

桌面端的 Windows 和 Mac 自动构建与 Release 发布步骤见[发布指南](releasing.md)。
