# MCHOSE Linux

> [!IMPORTANT]
> **非官方社区项目，与 MCHOSE（迈从）官方无关。** 本项目由社区独立维护，与 MCHOSE（迈从）及其关联公司**没有任何隶属、赞助、授权或背书关系**，也不是官方软件。项目不包含、也不使用官方固件、官方客户端代码、官方安装包或官方素材。`MCHOSE`、`M HUB` 等名称与标识归其权利人所有，本项目仅在说明兼容设备时以指明来源的方式提及。详见 [NOTICE.md](NOTICE.md)。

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

- 桌面应用 `/usr/bin/mchose-linux`：只读列出本机 MCHOSE hidraw 节点（型号、VID:PID、usage page 等），并标出 GLW 配置集合（`0001:0000`）；
- 设备页的 **GLW 只读探测**：只打开 MCHOSE 的 `0001:0000` 集合，只发送已确认的读命令 `0x04`（base block）与 `0x05`（active profile block），显示设备返回的精确电量与充电状态（K99 V3 2.4G 已实测，2026-12-30）；
- 设备序列号默认显示为 `<redacted>`，不进入界面与日志；
- `.deb` 目前只装桌面应用；`mchose` CLI 需从源码运行：
  - `cargo run -p mchose-cli -- list [--json] [--full]`（`--full` 才输出原始序列号）；
  - `cargo run -p mchose-cli -- probe [--device /dev/hidrawN] [--json]`：真机只读探测（只对 MCHOSE `0001:0000` 节点生效，只发送 `0x04`/`0x05`）；
  - `cargo run -p mchose-cli -- probe --mock [--json]`：用合成设备验证同一套只读流程，不接触任何真实节点；
  - `cargo run -p mchose-cli -- replay <webhid-log.json> [--json]`：离线回放 `tools/webhid-logger.js` 或 `tools/webhid-read-probe.js` 的本地日志。

当前仍**不包含任何写入、恢复出厂或固件升级命令**：所有写命令都要先有 A 级证据（写前/写后读 + 重连回读），才会进入稳定版。

## 文档

- 参与开发：[CONTRIBUTING.md](CONTRIBUTING.md)；安全问题：[SECURITY.md](SECURITY.md)；许可与商标说明：[NOTICE.md](NOTICE.md)；变更记录：[CHANGELOG.md](CHANGELOG.md)
- 项目规划、协议取证计划、构建与发布流程、开发交接记录由维护者本地保存，**不随本仓库发布**。

## 免责声明

MCHOSE、M HUB 等名称和标识归其权利人所有；本项目仅在描述兼容设备时以指明来源的方式提及这些名称，不使用官方 Logo、官方素材或官方代码。本项目是社区独立开发的开源项目，**与迈从（MCHOSE）没有隶属、赞助、授权或背书关系**，也不是官方软件。项目目标是与 Windows 版 M HUB 功能对齐，但不承诺逐像素复刻，也不保证未公开协议在厂商更新后保持不变。当前版本不提供任何设备写入、固件升级或恢复出厂功能。使用前请自行备份配置并评估风险。完整声明见 [NOTICE.md](NOTICE.md)。

## 许可证

[GPL-3.0-or-later](LICENSE)
