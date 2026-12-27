# MCHOSE Linux

面向 Linux 的 MCHOSE 外设配置工具（非官方社区项目）。目标是让 MCHOSE 键盘/鼠标在 Linux 本地即可配置，不依赖 Windows、Wine、Electron 或浏览器 WebHID；标准键盘、鼠标和媒体键始终由 Linux 内核处理。

首个完整验证设备是 **K99 V3**，其他型号按协议族逐步扩展。

> **v0.1.0 只有只读设备枚举**，不包含任何配置写入、固件升级或恢复出厂功能。

## 安装

目前只提供 x86_64 `.deb`（Debian 12 / 13、Ubuntu 22.04 及以后）。RPM、AppImage、AUR 与 arm64 包尚未发布。

```bash
# 1. 从 Releases 下载 .deb 与 SHA256SUMS：
#    https://github.com/HughWilliams2000/mchose-linux/releases/latest
sha256sum -c SHA256SUMS

# 2. 安装（包内自带 udev 规则与 post-install 脚本）
sudo apt install ./mchose-linux_0.1.0_amd64.deb

# 3. 重新插拔键盘或接收器，让 udev 规则生效
```

**权限说明**：规则使用 udev `uaccess`（不使用 `0666`），并且只授权 `bInterfaceProtocol=="00"` 的配置接口。安装并重插后，`getfacl /dev/hidraw*` 中应当只有配置接口节点带 `user:<you>:rw-`，键盘/鼠标接口不会获得会话 ACL。若旧版本规则留下过 ACL，重新插拔设备或重启即可清除。

**验证范围**：v0.1.0 的 x86_64 `.deb` 只在 Debian 13 x86_64 上做过安装与启动验证；其他发行版与架构未验证。

## 当前能做什么

- 桌面应用 `/usr/bin/mchose-linux`：只读列出本机 MCHOSE hidraw 节点（型号、VID:PID 等）；
- 设备序列号默认显示为 `<redacted>`，不进入界面与日志；
- `.deb` 目前只装桌面应用；`mchose` CLI 需从源码运行：`cargo run -p mchose-cli -- list [--json] [--full]`（`--full` 才输出原始序列号）。

## 文档

- 规划与基线：[项目规划](docs/00-project-plan.md)、[K99 V3 设备基线](docs/01-technical-baseline.md)
- 协议取证（Linux-only，Chrome WebHID + usbmon）：[取证与验收计划](docs/02-protocol-capture-plan.md)、[Debian 13 + Chrome WebHID 指南](docs/03-linux-webhid-guide.md)
- 构建与发布：[Git 与发布流程](docs/04-git-and-release.md)，开发环境依赖与构建命令也在这里
- 开发交接与实测记录：[HANDOFF.md](HANDOFF.md)
- 参与开发：[CONTRIBUTING.md](CONTRIBUTING.md)；安全问题：[SECURITY.md](SECURITY.md)

## 免责声明

MCHOSE、M HUB 等名称和标识归其权利人所有。本项目是社区开发的开源项目，**与迈从（MCHOSE）没有隶属、赞助或授权关系**。项目目标是与 Windows 版 M HUB 功能对齐，但不承诺逐像素复刻，也不保证未公开协议在厂商更新后保持不变。使用前请自行备份配置并评估风险。

## 许可证

[GPL-3.0-or-later](LICENSE)
