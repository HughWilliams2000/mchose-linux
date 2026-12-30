# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/) 和 SemVer 的基本约定。

## [Unreleased]

### Added

- MCHOSE Linux 项目骨架、项目规划、技术调研基线、Linux WebHID 取证指南和发布文档；
- Tauri 2 桌面壳与静态 Web UI 骨架；
- `mchose list [--json]`：只读枚举 Linux hidraw 节点；
- udev `uaccess` 规则、安装脚本、CI 与 Linux 打包工作流；
- `tools/webhid-logger.js`、`tools/usbmon-capture.sh` 和 `tools/check-env.sh`。
- GitHub 仓库元数据、VSCode 任务、Cline 规则和开发者交接文档；
- 首版优先级调整为 Debian 13 x86_64 `.deb`，并确认不提供预编译 Arch `.pkg.tar.zst`。
- 新 crate `mchose-protocol`：GLW 帧编解码（`0x55` 请求 / `0xAA` 回复，含长度、偏移与校验和，严格拒绝畸形帧）、只读命令 `0x04`/`0x05` 与 block 布局、`MockGlwDevice` 合成设备、`tools/webhid-logger.js` 日志回放。帧布局目前是 B/C 级假设（来自公开社区记录），尚未用真机取证；
- `mchose-hid` 解析 sysfs `report_descriptor` 的 usage page / usage，并提供 GLW 配置集合（`0001:0000`，且必须是 MCHOSE 厂商 ID）的选择逻辑；`FF31`/`FF70` 与键盘、鼠标集合保持不探测；
- `mchose probe --mock [--json]`：用合成设备跑通只读探测流程（真机只读探测未开启）；
- `mchose replay <webhid-log.json> [--json]`：离线回放本地 WebHID 日志，重组 base/profile block 并解码电量；
- `mchose list` 增加 usage 列并标注 `[GLW-CONFIG]`；桌面 UI 设备卡片显示 usage 与 GLW 标记。
- `tools/webhid-read-probe.js`：Chrome 控制台只读探测脚本，只发送 GLW 读命令 `0x04`/`0x05`（56+8 分片），记录请求/回复并按 `mchose-webhid-log/1` 保存，可用 `mchose replay` 离线验证帧布局假设。
- **真机只读探测（hidraw 路径）**：`mchose probe [--device /dev/hidrawN] [--json]` 与桌面设备页的“GLW 只读探测”按钮。只打开 MCHOSE 的 GLW 配置集合（`0001:0000`），只发送 `0x04`/`0x05` 读命令；2026-12-30 在 K99 V3 2.4G（`3837:3033`，`/dev/hidraw1`）上实测返回 75%（未充电），base/profile block 与 WebHID 抓包一致；
- `mchose-hid::channel`：工作区里唯一打开 `/dev/hidraw*` 做 I/O 的模块，只接受 `/dev/hidraw<N>` 路径，`O_NONBLOCK` 打开后按 1 ms 轮询读（无 `unsafe`，只用 `libc::O_NONBLOCK` 常量）；
- `mchose-core::transport::HidrawTransport` 与 `mchose-core::probe::probe_hidraw` / `ProbeError`：把 GLW 帧接到真实节点，桌面端只把解码后的电量传给前端；
- `mchose-protocol::glw::{READ_ONLY_COMMANDS, is_read_only_command}` 与 `ExchangeError::Disallowed`：读命令白名单收进协议层；
- `mchose replay` 新增“设备回复总览”：`replay::replies()`/`replay::reply_groups()` 把日志里所有设备回复按命令分组（含没能和请求配对的那些），用来读官方页面的会话 A（`0x03`/`0xf1`/`0xf2`/`0xa9` 的回复会明确标注“未确认：仅观察记录，项目不会发送”），`--json` 同步增加 `replies` 与 `reply_commands`；
- `tools/webhid-logger.js` 记录被拒绝的 WebHID 调用（`logger:tx-rejected`，含方法名、reportId 与错误文本，并在 Console 打 `console.warn`）；上次会话 A 只有 `tx` 没有 `rx` 的原因是 `InvalidStateError`，现在从日志本身就能看出来。
- `mchose replay` 新增“无回复诊断”（`replay::diagnose()` / `CaptureDiagnosis`）：当日志里一帧回复都没有时，直接列出请求数、原始输入报告数、`device:attached` 是否出现、以及 `open()` / report 调用的拒绝原因（相同文本合并为 `×N`）；`--json` 同步增加 `diagnosis` 对象；
- `mchose-protocol::frame::{Frame::decode_unchecked, Frame::checksum_verified}` 与 `replay::decode_report_bytes_unchecked`：官方网页的 GLW 驱动只按 magic / 命令 / 长度（`<=` 请求长度）/ 偏移匹配回复，**从不重算回复校验和**；K99 V3 的 `0x03` 回复（38 字节，`0x38` 而非按 `0x04`/`0x05` 规则算出的 `0x80`）和 `0xa9` 回复（校验和只覆盖 `len` 字节）都不符合 `0x04`/`0x05` 的校验规则。回放现在按官方页面的方式读取回复，`mchose replay` 对 2026-12-30 的会话 A 日志从“61 帧请求、56 帧有回复”变为 **61/61**，`0x03`/`0xa9` 不再被误报为“无回复”；`--json` 增加 `unverified_replies`，文本输出对这类回复单独标注；**block 重组仍然只接受校验和验证通过的回复**（`replay::blocks`），所以电量证据不受影响；
- x86_64 `.deb` 安装验收通过（2026-12-30）：`sudo apt install --reinstall ./target/release/bundle/deb/mchose-linux_0.1.0_amd64.deb` 后启动应用，设备页点“读取电量”显示 `hidraw1 · /dev/hidraw1`、`MCHOSE K99 V3 2.4G`、`电量 75%`、`充电 否`；同一设备在官方网页上显示 80% 是因为官方页面把精确电量按 10% 档位取整。
- `tools/webhid-logger.js` 不再只在粘贴瞬间和 `connect` 事件上挂 `inputreport` 监听：`open()`、`requestDevice()` 返回的设备、以及任何一次 `sendReport`/`sendFeatureReport`/`receiveFeatureReport` 调用的 `this` 都会补挂（`device:attached` 会记录一次），并新增 `logger:open-rejected` 与 Console 的 `[MCHOSE] open rejected: ...`。2026-12-30 的会话 A 日志（92 帧 `tx`、0 帧 `rx`、无 `device:attached`）就是旧版没有挂上监听导致的——“先粘 logger 再连接设备”时 `getDevices()` 是空的，而 `requestDevice()` 不会触发 `connect` 事件。

### Changed

- `mchose replay` 的“设备回复总览”现在也会列出校验和不符合 `0x04`/`0x05` 规则的回复帧，并在文本输出里标注数量；
- `crates/mchose-protocol/src/glw.rs` 记录官方网页 GLW 驱动（`3837:3033` 走 `manufacture === "glw"` 分支）的命令语义，仅作取证记录，**不会发送**：`0x03` = `getInfo`（读 56 @0；实际回 38 字节：`u16` LE 固件 `0x0134` = 1.34、`u16` LE RF 固件 `0x0131` = 1.31、`0xffff`、ASCII `,Sep 22 2026,09:59:44`、`2.4G Dongle`，与官方固件清单 `fwVersion: 134` / `rfFwVersion: 131` / `Dongle_V131_20260922` 一致）、`0x05` = `getFuncConfig(profile)`（读 64 @`64*profile`）、`0x06`/`0x09`/`0x0e` = 写（profile/键位/基础块）、`0x07`/`0x08` = `getKeyMatrix`（按 512 字节步长分块）、`0xa0` = `getKeyTrigger`（每层 1024 字节）、`0xa9` = `endCalibration`（写形命令）、`0xf1`/`0xf2` = `get/setCustomData`（56 字节分块的 JSON 参数区）；同一段文档还给出 `0x05` block 的官方字段释义（`rf_battery = 127 & e[32]`、`isCharging = e[32] >> 7 & 1`、`e[4]` 回报率、`e[35]` 休眠时间等），解释了 12-29/12-30 两次抓包里偏移 `4`、`35` 变化的原因；
- 记录电量显示差异：官方页面把设备回报的精确电量按 10% 档位显示（档位表 `75-84` → `80`），所以同一台设备在官方页面显示 **80%**、本项目解码为 **75%**（`profile[32] = 0x4b`，未充电），两者并不矛盾；
- `mchose-protocol::transport::exchange` 现在在写入前强制只读命令白名单（非 `0x04`/`0x05` 或回复帧直接返回 `ExchangeError::Disallowed`，不会写出任何字节），并跳过与本次请求无关的 input report（键盘报文、其它命令的应答）继续等真正的回复，直到超时；
- `mchose probe` 不带 `--mock` 时走真机只读路径（此前会报错退出）；`--mock` 与真机共用同一套 `probe()` 与分片逻辑；
- 桌面 UI 首页新增“GLW 只读探测”面板（只读、按钮触发），状态栏与说明文字改为“只读 · 0x04/0x05”；Rust 端新增 `probe_glw_device` 命令，只把解码后的电量/充电传给 WebView，block 数据不出 Rust；
- `mchose list` 末尾的提示改为说明 `mchose probe` 只会打开 GLW 配置集合并只发送读命令。
- **GLW 帧布局修正为真机确认的 8 字节帧头**（2026-12-29，K99 V3 2.4G `3837:3033`，A 级读证据）：帧头是 `magic cmd 00 sum len offLo offHi 00`，数据区是第 `8..63` 共 56 字节（此前误按 7 字节帧头、57 字节数据区）。修正后 `profile[32] = 0x4b` → 75%（未充电），而旧布局会读成 0%；`base`/`profile` 的尾部填充（`0xa2`/`0x10`）也不再被中间的 `0x00` 打断；常量 `0x64` 从偏移 10 改到偏移 25（`CONSTANT_100_OFFSET`，实测偏移 10 是 `0x03`）；`tools/webhid-read-probe.js` 同步改到 8 字节帧头。解码同时接受“校验和包含第 7 字节”的变体（实测该字节恒为 `0x00`，两者无法区分）。
- `mchose-protocol` 的证据等级由 B/C 假设升级为 A 级（仅读）：`frame.rs` 的单元测试改用真机抓包的四帧回复；`mchose replay` 对真机日志输出 75%（未充电）。
- `tools/usbmon-capture.sh` 在没有 `tshark` 时回退到 `dumpcap`；`tools/check-env.sh` 增加 dumpcap、wireshark 组、debugfs 挂载、usbmon 设备文件和 udev 规则内容检查。
- `report_descriptor_len` 改为 sysfs `report_descriptor` 的实际字节数（此前读到的是 sysfs 页大小 4096）。
- 设计/规划文档（`docs/`，含原根目录的 `HANDOFF.md`）改为维护者本地保存并加入 `.gitignore`，不再随仓库发布；README、CONTRIBUTING、`tools/` 中对应的公开链接已移除；
- README 顶部增加显著的“非官方、与 MCHOSE（迈从）官方无关”声明，并说明不使用官方 Logo、官方素材或官方代码。

### Security

- 当前不提供任何设备写入命令、固件升级或恢复出厂功能。
- 不接管标准键盘、鼠标或 Consumer Control 接口。
- 只读命令白名单在两层强制：`mchose-protocol` 的 `exchange()` 在写入前校验，`mchose-core` 的 `HidrawTransport` 再校验一次（绕过 `exchange` 也无法把写入、回复帧或畸形报文写进节点）；
- 真机节点只在通过 `mchose-hid::select_glw_config_node`（MCHOSE 厂商 ID + `0001:0000`）后才打开；`mchose probe --device` 只能从已枚举结果里挑，且仍要求该节点通过同一判断；`/dev/hidraw*` 之外、键盘/鼠标/`FF31`/`FF70` 集合都会被拒绝。

### Fixed

- 序列号脱敏单元测试不再把真实设备序列号当夹具，改用合成值 `SYNTHETIC_SERIAL`；随后用 `git filter-repo` 重写了全部历史，公开仓库中已检索不到真实序列号（细节见维护者本地的 `docs/HANDOFF.md` 2.1 节第 7 条，不随仓库发布）。

## [0.1.0] - 2026-12-27

初始开发骨架。

### Added

- 首个发布（2026-12-27）：仅 `mchose-linux_0.1.0_amd64.deb`（x86_64，2,741,906 B，由 GitHub Actions 在 Ubuntu 22.04 上构建），当前资产 `sha256:69073ce0d55ddd3fbfe75ce5c8b34acd2cf1ef831310a8a40c7bc179e047b39f`，附带 `SHA256SUMS`；RPM/AppImage/AUR/arm64 尚未提供。

### Changed

- 发布流水线收窄为单个 `ubuntu-22.04`（amd64）任务、只构建 `.deb`；`bundle.targets` 同步改为 `deb`；
- `actions/checkout` 升级到 v6，以支持 SHA-256 对象格式的仓库；
- udev 规则只对 `bInterfaceProtocol=="00"` 的配置接口授权 `uaccess`，键盘（`01`）/鼠标（`02`）hidraw 节点不再获得会话 ACL；
- `mchose list --json` 默认把设备序列号（`HID_UNIQ`）显示为 `<redacted>`，新增 `--full` 才输出原始序列号；桌面 UI 不再显示序列号；
- Tauri 配置加上最小化 CSP，`capabilities/default.json` 不再授予任何 `core:*` 权限（仅保留应用自身的只读枚举命令）；
- 发布流水线权限按 job 拆分（`packages` 只读、`release` 可写），第三方 action 固定到 commit SHA，Rust 工具链改用 runner 自带 `rustup`；
- 构建时用 `--remap-path-prefix` 重写 `$CARGO_HOME`/`$RUSTUP_HOME`/工作区路径，并设置 `[profile.release] strip = "symbols"`，产物不再包含构建机路径与用户名；
- 设备报告模板和 `tools/usbmon-capture.sh` 增加序列号与整总线抓包提示。

### Security

- 收紧 udev 规则授权范围，避免桌面会话进程读取原始按键/指针报文；
- 默认脱敏设备序列号，避免在 issue、日志和截图中泄露；
- 桌面 WebView 启用 CSP 并移除 `core:*` 权限，缩小攻击面。

### Notes

- 仅只读设备枚举；不包含任何设备写入、固件升级或恢复出厂功能。
- 首次正式安装包已在本机完成 `apt install` 与 GUI 启动验收；`.rpm`、AppImage、pacman/AUR 与 arm64 尚未验证。
- `v0.1.0` 标签在首次构建 draft 后因安全加固被重指到 `9134b83`；2026-12-27 又因测试夹具误用真实设备序列号而用 `git filter-repo` 重写历史（`9134b83→5300b5d`）、强推 `main` 与标签，并由 CI 重建、重新发布 release 资产。加固前的 `a59bf7b2…` 与重写前的 `6bd65e97…` 均已作废。当晚仓库又被删除重建两次（先为清除真实序列号历史，再为把内部设计文档 `docs/` 移出仓库并清理历史），最终 `main` = `fc41dfa`（15 个提交）、标签 `v0.1.0` 指向同一提交；此前所有旧摘要（`a59bf7b2…`、`6bd65e97…`、`21705e16…`）作废，请以 release 页的 `SHA256SUMS` 为准。
- 若曾安装加固前的草稿包，升级后请重新插拔设备或重启，否则 udev 会保留旧的持久 `uaccess` 标记（详见维护者本地的 `docs/HANDOFF.md` 2.1 节，不随仓库发布）。
