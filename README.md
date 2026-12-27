# MCHOSE Linux

面向 Linux 的 MCHOSE 外设配置工具（非官方社区项目）。目标是在不依赖 Windows、Wine、Electron 或浏览器 WebHID 的前提下，提供接近 M HUB 的本地配置体验，并让标准键盘、鼠标和媒体键继续由 Linux 内核处理。

项目名为 **MCHOSE Linux**，GitHub 仓库为 <https://github.com/HughWilliams2000/mchose-linux>。首个完整验证设备是 **K99 V3**；在平台和协议稳定后，再按协议族扩展到其他 MCHOSE 型号。

> 当前处于开发骨架阶段：仅实现只读的 Linux hidraw 枚举，尚未开放按键、灯效或性能写入。**请勿在验证完成前用本项目向设备发送未经验证的命令。**

## 项目状态

| 项目 | 状态 |
| --- | --- |
| 项目规划 | [v0.3 / 已确认](docs/00-project-plan.md) |
| 技术调研基线 | [K99 V3 首发设备基线](docs/01-technical-baseline.md) |
| 协议取证 | [Linux-only 取证与验收计划](docs/02-protocol-capture-plan.md) |
| 网页版测试 | [Debian 13 + Chrome WebHID 指南](docs/03-linux-webhid-guide.md) |
| Git / 发布 | [Git 与发布流程](docs/04-git-and-release.md) |
| 接手开发 | [VSCode / Cline 交接文档](HANDOFF.md) |
| 许可证 | GPL-3.0-or-later |
| 设备枚举 | `mchose list [--json] [--full]`，只读 sysfs，不打开 `/dev/hidraw`；默认隐藏设备序列号 |
| 配置写入 | 尚未开放 |
| Linux 安装包 | 已发布 [`v0.1.0`](https://github.com/HughWilliams2000/mchose-linux/releases/tag/v0.1.0)（x86_64 `.deb`；RPM/AppImage/AUR/arm64 尚未提供） |

> **当前优先级**：先在当前 Debian 13 主机上完成 **x86_64 `.deb`** 的构建、安装、启动与基础验证。RPM、arm64、AppImage、AUR 和其他发行版后续再推进；首版不提供预编译 Arch `.pkg.tar.zst`。

## 安装（当前仅提供 x86_64 `.deb`）

```bash
# Debian / Ubuntu（x86_64 使用 amd64，arm64 使用 arm64）
sudo apt install ./mchose-linux_<version>_amd64.deb

# Fedora（x86_64 使用 x86_64，arm64 使用 aarch64）
sudo dnf install ./mchose-linux-<version>-1.x86_64.rpm

# AppImage
chmod +x mchose-linux_<version>_amd64.AppImage
./mchose-linux_<version>_amd64.AppImage

# Arch Linux / AUR（首个 AUR 版本发布后）
git clone https://aur.archlinux.org/mchose-linux-bin.git
cd mchose-linux-bin
makepkg -si
```

`v0.1.0` 已发布，目前只有 x86_64 `.deb`（从 [Releases](https://github.com/HughWilliams2000/mchose-linux/releases/tag/v0.1.0) 下载，并用同页的 `SHA256SUMS` 校验）。RPM、AppImage、AUR 与 arm64 包尚未发布，上面的对应命令暂时不可用。安装包会包含 udev 规则和 post-install 脚本；首次安装后重新插拔设备即可。

## 目标能力

- K99 V3 有线 / 2.4G 识别、电量、充电、固件与配置信息；
- 99 键布局、层、旋钮、改键、宏与快捷指令、SOCD / MT / TGL / CB；
- 灯效、逐键灯、独立氛围灯、GIF 灯效、音乐律动；
- 回报率、休眠、Win 锁、Windows / macOS 模式；
- 板载配置槽、备份与恢复、导入导出；
- CLI、桌面 UI、udev 权限集成、可复现的抓包回放测试。

“所有 MCHOSE 用户”是长期目标，不是 v1.0 的一次性交付范围。v1.0 先保证 K99 V3 本地配置完整可用，并让新增设备族有清晰的协议模块和验收路径。

### 与 Windows 官方客户端的区别

硬件配置能力是目标；以下依赖 Windows 或厂商在线服务的功能不承诺 1:1：

- Windows 音频驱动、THX 和系统级窗口/游戏监控；
- 云账户、云同步、云端社区和跨设备神光同步；
- 通过蓝牙进行驱动配置（官方 M HUB 也不支持）。

固件升级不在 v1.0 中，必须先完成独立的协议、供电和恢复设计。

UI 的功能、操作流程和结果以 Windows 版 M HUB 为基准；视觉可以按 Linux 桌面适配，但不做逐像素复刻。

## Linux 支持矩阵

| 发行版 | 包 | 架构 |
| --- | --- | --- |
| Debian 12 / 13 | `.deb` | x86_64, aarch64 |
| Ubuntu 22.04 及以后 | `.deb` | x86_64, aarch64 |
| Fedora 39 及以后 | `.rpm` | x86_64, aarch64 |
| Arch Linux / Arch Linux ARM | AUR/PKGBUILD、AppImage | x86_64, aarch64 |
| 其他 glibc ≥ 2.35 的发行版 | AppImage | x86_64, aarch64 |

- 构建基线固定为 Ubuntu 22.04 / glibc 2.35；
- 不提供 32 位 x86 或 armv7；
- `.deb`、`.rpm` 和 AppImage 的依赖模型不同，不会用同一个文件宣称适配所有发行版；
- 已确认不提供预编译 Arch `.pkg.tar.zst`；Arch 仍以 AUR/PKGBUILD 或 AppImage 为后续方向。

发布包会逐步在 GitHub Actions 中构建。当前先把 x86_64 `.deb` 跑通；`.rpm`、AppImage、AUR 源包和 arm64 是后续目标。当前仓库还没有实际发布版本。

## 开发环境

在 Debian 13 上（当前主要开发环境）。Tauri 2.13.1 要求 Rust 1.92 或更新版本：

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential curl file libayatana-appindicator3-dev \
  libfuse2t64 librsvg2-dev libssl-dev libwebkit2gtk-4.1-dev \
  libxdo-dev pkg-config wget

cargo install tauri-cli --version 2.13.1 --locked
```

如果系统没有 `libfuse2t64`，使用 `libfuse2`。Tauri 2 需要 WebKitGTK 4.1。

项目的设备后端和 CLI 是 Rust；UI 是 Tauri 2 WebView 中的静态 HTML/CSS/JS，不需要 Node.js 构建链。选择 Tauri 而不是直接复用 K99 V2 的 GTK 代码，原因见 [ADR 0001](docs/adr/0001-ui-framework.md)。

### 常用命令

```bash
# 查看当前 Linux hidraw 节点（只读）
# 默认把设备序列号（HID_UNIQ）显示为 <redacted>；--full 才会输出原始序列号
cargo run -p mchose-cli -- list
cargo run -p mchose-cli -- list --json
cargo run -p mchose-cli -- list --json --full

# 启动桌面壳
cargo tauri dev

# 格式、检查、测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 当前优先：仅构建 x86_64 .deb
cargo tauri build --bundles deb

# 生成本地 Linux 包（默认只构建 deb；BUNDLES=deb,rpm 可指定其他打包器）
scripts/build-packages.sh
```

### udev 权限

当前开发用规则覆盖 K99 V3 的 `3837:2020` 与 `3837:3033`，采用 `uaccess` 而不是 `0666`。规则只授权 `bInterfaceProtocol=="00"` 的配置接口，键盘（`01`）和鼠标（`02`）hidraw 节点不会拿到会话 ACL，按键/指针报文仍只由内核 HID 驱动读取：

```bash
sudo cp udev/70-mchose.rules /etc/udev/rules.d/70-mchose.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw
# 重新插拔键盘或接收器
```

如果更新规则后 `getfacl /dev/hidraw*` 仍显示键盘/鼠标节点带 `user:<you>:rw-`，说明 udev 数据库里还留着旧规则写下的持久 `uaccess` 标记，重新插拔设备或重启即可清掉（细节见 [`HANDOFF.md`](HANDOFF.md) 2.1 节）。

## Linux-only 协议取证

本项目不需要 Windows 抓包。请在自己装有 Chrome 的 Debian 13 主机上：

1. 打开官方 WebHID 驱动：<https://www.mchose.com.cn/#/connectDevice>；
2. 在 DevTools Console 中加载 [`tools/webhid-logger.js`](tools/webhid-logger.js)；
3. 用 [`tools/usbmon-capture.sh`](tools/usbmon-capture.sh) 同步抓 USB 总线；
4. 保存 WebHID JSON 日志与 pcapng，交给协议分析流程。

完整步骤见 [Linux WebHID 测试指南](docs/03-linux-webhid-guide.md)。环境自检：

```bash
tools/check-env.sh
```

首次测试只做只读设备和低风险灯效/开关，不要执行固件升级或恢复出厂。

## 仓库约定

- 默认分支 `main`，版本标签形如 `v0.1.0`；
- 提交信息采用 `type(scope): summary`；
- `reference/` 是本地厂商安装包和原始研究材料，已被 `.gitignore` 排除，不提交到仓库；
- 原始抓包放 `captures/`，同样不提交；可公开的脱敏 fixture 才进入 `tests/fixtures/`；
- 许可证为 GPL-3.0-or-later，贡献前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 免责声明

MCHOSE、M HUB 等名称和标识归其权利人所有。本项目是社区开发的开源项目，**与迈从（MCHOSE）没有隶属、赞助或授权关系**。项目目标是使功能与操作效果对齐 Windows 版 M HUB，但不承诺逐像素复刻，也不保证未公开 API 在厂商更新后保持不变。使用前请自行备份配置，并确认风险。

## 许可证

[GPL-3.0-or-later](LICENSE)
