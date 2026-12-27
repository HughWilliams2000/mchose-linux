# 参与 MCHOSE Linux

这是一个面向 Linux 的社区项目，目标是让 MCHOSE 设备获得可靠、可审计的本地配置支持。协议工作涉及真实硬件，安全优先于功能数量。

## 安全规则

1. **没有证据不写设备**：不要提交猜测命令、未验证的字段写入或固件命令。
2. **不要触碰标准接口**：不卸载内核 HID 驱动，不接管普通键盘/鼠标/Consumer Control 接口。
3. **只读优先**：协议支持应先完成只读、模拟设备、单元测试和抓包回放，再开放写入。
4. **不提交厂商专有资源**：不提交安装包、提取出的 `app.asar`、官方图片/页面源码或固件文件。
5. **提交协议事实时必须附证据**：设备固件、连接方式、原始/脱敏回包、来源和证据等级；证据分级定义见维护者本地的协议取证计划（`docs/02-protocol-capture-plan.md`，不随仓库发布）。

## 新增设备族

设备支持按协议族和型号推进，不要求一次覆盖所有 MCHOSE 产品。一个可合并的设备支持应包含：

- VID/PID（含共享 PID 的型号/产品字符串说明）；
- 识别规则，不使用 `hidrawN` 编号；
- 配置集合与报告描述符条件；
- 只读协议和写前/写后回读证据；
- 模拟设备、fixture 和负向测试；
- 真机验收记录，至少覆盖目标连接方式；
- 权限规则（如有新增 VID/PID）；
- 能力表，不支持的项明确隐藏/禁用。

## 开发流程

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo tauri build --bundles deb,rpm,appimage,pacman
```

- 使用 Rust stable；
- 提交信息采用 `type(scope): summary`，例如 `feat(k99v3): add profile readback`；
- UI 逻辑应调用 Rust 的类型化命令，不把协议字节硬编码在 JavaScript 中；
- 对用户可见的默认值、恢复默认和恢复出厂操作要有确认与备份；
- 修改打包、CI 或权限规则时，在 PR 中说明对 Ubuntu 22.04+、Debian、Fedora、Arch 的影响。

## 提交日志和资料

- 原始抓包放 `captures/`，不提交；
- 进入仓库的抓包 fixture 必须脱敏，并记录来源、固件和证据等级；
- 不加入与项目无关的用户数据；
- 需要企业邮箱或个人信息时，请使用公开联系方式。

## 许可证

贡献内容按 GPL-3.0-or-later 授权。直接复用其他 GPL 项目时，请保留版权和许可证信息，并在 PR 中说明来源。
