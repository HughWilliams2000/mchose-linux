# 开发与取证工具

这些工具用于 Debian 13 上的本地开发，目标是不依赖 Windows。工具只做只读枚举或抓包，不发送 HID 配置报文。

## `check-env.sh`

在自己的 Debian 主机上运行，输出操作系统、Rust、Chrome、hidraw 节点、MCHOSE USB 设备、udev 规则和抓包工具状态：

```bash
tools/check-env.sh
tools/check-env.sh --ssh
```

这适合把环境信息贴回 issue 或发给协作者；不会打开 `/dev/hidraw*`。

## `webhid-logger.js`

在 Chrome 中打开官方 WebHID 驱动后，把该文件内容粘贴到 DevTools Console。它会包装 `HIDDevice` 的发送方法并监听输入报告，不改变页面行为。

连接设备后，在关键操作前后打标记：

```js
mchoseHid.mark("baseline");
mchoseHid.mark("before lighting brightness 100 -> 50");
// 在网页上执行一个操作
mchoseHid.mark("after lighting brightness 50");
mchoseHid.save();
```

详细步骤见 [`docs/03-linux-webhid-guide.md`](../docs/03-linux-webhid-guide.md)。

## `usbmon-capture.sh`

在另一个终端采集 USB 总线流量：

```bash
sudo tools/usbmon-capture.sh
```

脚本会寻找 `3837:2020` 或 `3837:3033` 所在的 USB 总线，并启动 `tshark`。停止后用 Wireshark 打开 `captures/*.pcapng`，与 WebHID 日志的时间标记对照。原始抓包不提交到仓库，解析后的 fixture 才提交。
