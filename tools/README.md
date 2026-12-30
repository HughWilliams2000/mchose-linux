# 开发与取证工具

这些工具用于 Debian 13 上的本地开发，目标是不依赖 Windows。工具只做只读枚举或抓包。只有 `webhid-read-probe.js` 会主动发报文，而且只发送 GLW 只读命令 `0x04`/`0x05`；任何写、复位、固件或 OTA 命令都不在这些工具里。

## `check-env.sh`

在自己的 Debian 主机上运行，输出操作系统、Rust、Chrome、hidraw 节点、MCHOSE USB 设备、udev 规则和抓包工具状态：

```bash
tools/check-env.sh
tools/check-env.sh --ssh
```

这适合把环境信息贴回 issue 或发给协作者；不会打开 `/dev/hidraw*`。

## `webhid-logger.js`

在 Chrome 中打开官方 WebHID 驱动后，把该文件内容粘贴到 DevTools Console。它会包装 `HIDDevice` 的发送方法并监听输入报告，不改变页面行为。

如果页面的调用被拒绝（例如 `InvalidStateError`），日志里会多出一条 `logger:tx-rejected`（含方法名与错误文本），Console 也会打印 `[MCHOSE] sendReport rejected: ...`；`open()` 被拒绝记为 `logger:open-rejected`，Console 打印 `[MCHOSE] open rejected: ...`。

`inputreport` 监听会在第一次见到设备时挂上：`requestDevice()` 返回的设备、`open()`、以及任意一次 `sendReport`/`sendFeatureReport`/`receiveFeatureReport` 调用的对象都会补挂，并各记一条 `device:attached`。所以“先把 logger 粘好、再点网页连接设备”也能抓到回复——旧版只在粘贴瞬间和 `connect` 事件上挂，那时 `getDevices()` 还是空的，`requestDevice()` 又不触发 `connect`，结果就是只有 `tx` 没有 `rx`。`mchose replay` 会在这种日志末尾打印“无回复诊断”，直接指出缺少 `device:attached` 和拒绝原因。

回放回复时不要求校验和：官方页面只按 magic / 命令 / 长度（`<=` 请求长度）/ 偏移匹配回复，K99 V3 对 `0x03`、`0xa9` 的回复也确实不满足 `0x04`/`0x05` 的校验规则，`mchose replay` 会把这些帧单独计数（`--json` 的 `unverified_replies`）；重组 base/profile 块仍然只接受校验和通过的回复。官方页面的命令语义（`0x03` getInfo、`0x05` getFuncConfig、`0x07`/`0x08` getKeyMatrix、`0xa0` getKeyTrigger、`0xf1`/`0xf2` get/setCustomData、`0xa9` endCalibration 等）记录在 `crates/mchose-protocol/src/glw.rs` 的模块注释里，**项目本身仍然只发送 `0x04`/`0x05`**。

连接设备后，在关键操作前后打标记：

```js
mchoseHid.mark("baseline");
mchoseHid.mark("before lighting brightness 100 -> 50");
// 在网页上执行一个操作
mchoseHid.mark("after lighting brightness 50");
mchoseHid.save();
```

详细步骤见维护者本地的 `docs/03-linux-webhid-guide.md`（不随仓库发布）。

## `webhid-read-probe.js`

只读探测脚本，用来验证 GLW 帧布局。2026-12-29 已在 K99 V3 2.4G 接收器（`3837:3033`）上实测通过：4 帧全部有回复、校验和有效、`profile[32] = 0x4b`（75%）。在官方 WebHID 页面（不要先点网页的“连接设备”）粘贴到 DevTools Console 后：

```js
await mchoseReadProbe.connect();   // 选择 0001:0000 集合
await mchoseReadProbe.run();       // 只发送 0x04/0x05 各 56+8 字节
mchoseReadProbe.save();            // 下载 mchose-webhid-probe-<时间>.json
await mchoseReadProbe.close();
```

`connect()` 默认只列出 `0001:0000` 配置集合；如果选择框是空的，用 `await mchoseReadProbe.connect({ allCollections: true })` 手动挑键盘集合。

它只发送 `0x04`（读基础块）和 `0x05`（读活动配置块）各两段请求（偏移 `0`/长度 `56` 与偏移 `56`/长度 `8`），优先用 `sendReport`，失败时回退 `sendFeatureReport`，并把结果写成与 `webhid-logger.js` 相同的 `mchose-webhid-log/1` 日志。保存后离线回放：

```bash
cargo run -p mchose-cli -- replay ~/Downloads/mchose-webhid-probe-*.json
```

如果四帧全部超时，说明帧布局/校验和假设不成立，先记录结果，再去抓包找官方实际发送的帧，不要改发其他命令。已确认的帧结构（数据区从第 8 字节开始，第 7 字节为保留 `0x00`）见 `crates/mchose-protocol/src/frame.rs` 的模块注释。

## `usbmon-capture.sh`

在另一个终端采集 USB 总线流量：

```bash
sudo tools/usbmon-capture.sh
```

脚本会寻找 `3837:2020` 或 `3837:3033` 所在的 USB 总线，优先用 `tshark`，没有 `tshark` 时回退到 `dumpcap`（同样写入 pcapng）。停止后用 Wireshark 打开 `captures/*.pcapng`，与 WebHID 日志的时间标记对照。原始抓包不提交到仓库，解析后的 fixture 才提交。

抓包前需要 root 加载 usbmon，并确认 debugfs 已挂载：

```bash
sudo mount -t debugfs none /sys/kernel/debug   # 已挂载时会提示 busy，可忽略
sudo modprobe usbmon
ls /sys/kernel/debug/usb/usbmon                # 需要有 0u..Nu 设备文件
```

读取 `/sys/kernel/debug/usb/usbmon` 需要 root，所以这个脚本本身也要用 `sudo` 运行。分析 pcapng 需要 `tshark`（`sudo apt install tshark`）或直接用 Wireshark 图形界面。
