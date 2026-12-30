const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => Array.from(document.querySelectorAll(selector));

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

function hexId(value) {
  return value.toString(16).padStart(4, "0");
}

function usageLabel(device) {
  if (device.usage_page === null || device.usage_page === undefined) return null;
  if (device.usage === null || device.usage === undefined) return null;
  return `${hexId(device.usage_page)}:${hexId(device.usage)}`;
}

// The GLW config collection on the K99 V3 is the keyboard application
// collection 0001:0000; the vendor pages FF31/FF70 do not answer GLW frames.
function isGlwConfig(device) {
  return Boolean(device.is_mchose) && device.usage_page === 1 && device.usage === 0;
}

function deviceTag(device) {
  if (isGlwConfig(device)) return "GLW";
  if (device.is_mchose) return "MCHOSE";
  return "HID";
}

function deviceCard(device) {
  const card = element("article", `device-card${device.is_mchose ? " mchose" : ""}`);

  const head = element("div", "device-head");
  const titleBlock = element("div");
  const name = device.name || "未命名 HID 集合";
  titleBlock.append(
    element("h3", "device-name", name),
    element("div", "device-node", `${device.hidraw} · ${device.dev_path}`),
  );

  const tag = element(
    "span",
    `device-tag${device.is_mchose ? " mchose" : ""}`,
    deviceTag(device),
  );
  head.append(titleBlock, tag);

  const meta = element("dl", "device-meta");
  const appendMeta = (label, value, className) => {
    const dt = element("dt", "", label);
    const dd = element("dd", className || "", value);
    meta.append(dt, dd);
  };

  appendMeta("VID:PID", `${hexId(device.vendor_id)}:${hexId(device.product_id)}`);
  appendMeta("bus", String(device.bus));
  appendMeta("descriptor", `${device.report_descriptor_len} B`);
  const usage = usageLabel(device);
  if (usage) appendMeta("usage", usage);
  if (device.phys) appendMeta("phys", device.phys);
  // Device serials (HID_UNIQ) are intentionally not rendered: they identify a
  // specific unit and are redacted by the Rust backend before reaching the UI.

  card.append(head, meta);
  return card;
}

function emptyState(title, subtitle) {
  const box = element("div", "empty-state");
  box.append(element("strong", "", title), element("span", "", subtitle));
  return box;
}

function summaryChip(label, value) {
  const chip = element("span", "summary-chip");
  if (value !== undefined) {
    chip.append(document.createTextNode(`${label} `), element("strong", "", value));
  } else {
    chip.textContent = label;
  }
  return chip;
}

function renderDevices(devices) {
  const list = $("#device-list");
  const summary = $("#device-summary");
  list.replaceChildren();
  summary.replaceChildren();

  const mchoseCount = devices.filter((device) => device.is_mchose).length;
  summary.append(
    summaryChip("hidraw 节点", String(devices.length)),
    summaryChip("MCHOSE 节点", String(mchoseCount)),
    summaryChip("写入", "关闭"),
  );

  if (devices.length === 0) {
    list.append(
      emptyState(
        "没有发现 hidraw 节点",
        "确认键盘已连接，并检查 /dev/hidraw* 和 udev 规则",
      ),
    );
    return;
  }

  for (const device of devices) {
    list.append(deviceCard(device));
  }
}

async function loadDevices() {
  const button = $("#refresh-devices");
  const errorBox = $("#device-error");
  button.disabled = true;

  try {
    if (!window.__TAURI__?.core?.invoke) {
      throw new Error("未检测到 Tauri 运行时，请通过 cargo tauri dev 或安装包启动。");
    }

    const devices = await window.__TAURI__.core.invoke("list_hidraw_devices");
    if (!Array.isArray(devices)) {
      throw new Error("设备列表响应格式不正确。");
    }

    errorBox.classList.add("hidden");
    errorBox.textContent = "";
    renderDevices(devices);
  } catch (error) {
    errorBox.textContent = `设备枚举失败：${error instanceof Error ? error.message : String(error)}`;
    errorBox.classList.remove("hidden");
  } finally {
    button.disabled = false;
  }
}

// Read-only GLW probe: asks the Rust side to open the MCHOSE 0001:0000
// collection and send only the confirmed read commands 0x04/0x05. The blocks
// stay in Rust; only the decoded battery status reaches the UI.
async function probeGlw() {
  const button = $("#probe-glw");
  const errorBox = $("#probe-error");
  const result = $("#probe-result");
  button.disabled = true;
  result.replaceChildren();
  errorBox.classList.add("hidden");
  errorBox.textContent = "";

  try {
    if (!window.__TAURI__?.core?.invoke) {
      throw new Error("未检测到 Tauri 运行时，请通过 cargo tauri dev 或安装包启动。");
    }

    const status = await window.__TAURI__.core.invoke("probe_glw_device");
    if (!status) {
      result.append(summaryChip("状态", "未找到 GLW 配置集合（0001:0000）"));
      return;
    }

    result.append(summaryChip("节点", `${status.hidraw} · ${status.dev_path}`));
    if (status.name) result.append(summaryChip("设备", status.name));
    if (status.battery) {
      result.append(
        summaryChip("电量", `${status.battery.percent}%`),
        summaryChip("充电", status.battery.charging ? "是" : "否"),
      );
    } else {
      result.append(summaryChip("电量", "无法解析（block 布局与实测布局不符）"));
    }
  } catch (error) {
    errorBox.textContent = `只读探测失败：${error instanceof Error ? error.message : String(error)}`;
    errorBox.classList.remove("hidden");
  } finally {
    button.disabled = false;
  }
}

function switchPage(pageId) {
  for (const button of $$(".nav-item")) {
    const active = button.dataset.page === pageId;
    button.classList.toggle("active", active);
    if (active) {
      button.setAttribute("aria-current", "page");
    } else {
      button.removeAttribute("aria-current");
    }
  }

  let title = "设备";
  for (const page of $$(".page")) {
    const active = page.id === `page-${pageId}`;
    page.classList.toggle("active", active);
    if (active) {
      title = page.dataset.title || title;
    }
  }

  $("#page-title").textContent = title;
  document.title = `${title} · MCHOSE Linux`;
  window.scrollTo({ top: 0, behavior: "smooth" });
}

for (const button of $$(".nav-item")) {
  button.addEventListener("click", () => switchPage(button.dataset.page));
}

$("#refresh-devices").addEventListener("click", loadDevices);
$("#probe-glw").addEventListener("click", probeGlw);
loadDevices();
