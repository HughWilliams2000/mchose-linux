/*
 * MCHOSE Linux — read-only WebHID probe (GLW 0x04 / 0x05)
 * SPDX-License-Identifier: GPL-3.0-or-later
 *
 * Paste this file into Chrome DevTools (Console) on the official MCHOSE
 * WebHID page:
 *   https://www.mchose.com.cn/#/connectDevice
 *
 * It only ever sends the two documented GLW read commands:
 *   0x04  read base block      (56 + 8 bytes at offsets 0 and 56)
 *   0x05  read active profile  (56 + 8 bytes at offsets 0 and 56)
 * No write, reset, firmware or OTA command is implemented here.
 *
 * Frame layout, confirmed against a real K99 V3 2.4G receiver on 2026-12-29
 * (4/4 replies, checksums valid, profile[32] = 0x4b = 75 % battery):
 *   byte 0     magic (0x55 request / 0xaa reply)
 *   byte 1     command
 *   byte 2     0x00
 *   byte 3     checksum = (len + offLo + offHi + sum(data[56])) & 0xff
 *   byte 4     len
 *   byte 5..6  offset little-endian
 *   byte 7     0x00 (reserved; see parseReply for the checksum tolerance)
 *   byte 8..63 data (56 bytes)
 *
 * The probe uses the same JSON shape as tools/webhid-logger.js, so the saved
 * file can be replayed offline:
 *   cargo run -p mchose-cli -- replay ~/Downloads/mchose-webhid-probe-*.json
 *
 * Usage from the console (do not connect the official page first):
 *   await mchoseReadProbe.connect()   // HID chooser; pick the 0001:0000 collection
 *   await mchoseReadProbe.run()       // four read-only requests, prints a summary
 *   mchoseReadProbe.save()            // downloads mchose-webhid-probe-<stamp>.json
 *   await mchoseReadProbe.close()
 */
(() => {
  "use strict";

  if (window.mchoseReadProbe) {
    console.warn("[MCHOSE] read probe already installed");
    return;
  }
  if (!navigator.hid) {
    console.warn("[MCHOSE] navigator.hid is unavailable; use a Chromium browser with WebHID");
    return;
  }

  const REPORT_LEN = 64;
  // 55 cmd 00 sum len offLo offHi 00 | data[56]
  const HEADER_LEN = 8;
  const RESERVED_INDEX = 7;
  const MAGIC_REQUEST = 0x55;
  const MAGIC_REPLY = 0xaa;
  const CMD_READ_BASE_BLOCK = 0x04;
  const CMD_READ_ACTIVE_PROFILE = 0x05;
  const BLOCK_LEN = 64;
  const BATTERY_INDEX = 32;
  const TIMEOUT_MS = 1200;

  const READ_REQUESTS = [
    { command: CMD_READ_BASE_BLOCK, length: 56, offset: 0 },
    { command: CMD_READ_BASE_BLOCK, length: 8, offset: 56 },
    { command: CMD_READ_ACTIVE_PROFILE, length: 56, offset: 0 },
    { command: CMD_READ_ACTIVE_PROFILE, length: 8, offset: 56 },
  ];

  const startedAt = performance.now();
  const entries = [];
  let sequence = 0;
  let device = null;
  let transport = null;
  let listenerAttached = false;
  const waiters = [];

  const toBytes = (value) => {
    if (value instanceof DataView) {
      return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
    }
    if (value instanceof ArrayBuffer) {
      return new Uint8Array(value);
    }
    return new Uint8Array(value);
  };

  const hex = (value) =>
    Array.from(toBytes(value), (byte) => byte.toString(16).padStart(2, "0")).join(" ");

  const hexId = (value) => value.toString(16).padStart(4, "0");

  const record = (event, fields = {}) => {
    const entry = {
      seq: ++sequence,
      timestamp: new Date().toISOString(),
      elapsed_ms: Math.round(performance.now() - startedAt),
      event,
      ...fields,
    };
    entries.push(entry);
    return entry;
  };

  const sum8 = (bytes) => {
    let total = 0;
    for (const byte of bytes) total = (total + byte) & 0xff;
    return total;
  };

  // 55 cmd 00 sum len offLo offHi 00 data[56]
  // sum = len + offLo + offHi + data[56] (the data area is zero for read requests).
  const buildRequest = (command, length, offset) => {
    const frame = new Uint8Array(REPORT_LEN);
    frame[0] = MAGIC_REQUEST;
    frame[1] = command & 0xff;
    frame[2] = 0x00;
    frame[4] = length & 0xff;
    frame[5] = offset & 0xff;
    frame[6] = (offset >> 8) & 0xff;
    frame[3] = (frame[4] + frame[5] + frame[6] + sum8(frame.subarray(HEADER_LEN))) & 0xff;
    return frame;
  };

  // aa cmd 00 sum len offLo offHi 00 data[56]
  const parseReply = (input) => {
    let bytes = toBytes(input);
    if (bytes.length === REPORT_LEN + 1 && bytes[0] === 0x00) {
      bytes = bytes.subarray(1);
    }
    if (bytes.length !== REPORT_LEN) {
      return { ok: false, reason: `length ${bytes.length} != ${REPORT_LEN}` };
    }
    if (bytes[0] !== MAGIC_REPLY) {
      return { ok: false, reason: `magic 0x${bytes[0].toString(16)} != 0xaa` };
    }
    const command = bytes[1];
    const storedSum = bytes[3];
    const length = bytes[4];
    const offset = bytes[5] | (bytes[6] << 8);
    const payload = bytes.subarray(HEADER_LEN);
    const expectedSum =
      (length + (offset & 0xff) + ((offset >> 8) & 0xff) + sum8(payload)) & 0xff;
    // Byte 7 was 0x00 in every captured frame, so a device that includes it in
    // its sum cannot be told apart from one that does not; accept both.
    const reservedByte = bytes[RESERVED_INDEX];
    const reservedSum = (expectedSum + reservedByte) & 0xff;
    if (storedSum !== expectedSum && (reservedByte === 0 || storedSum !== reservedSum)) {
      return {
        ok: false,
        reason: `checksum 0x${storedSum.toString(16)} != 0x${expectedSum.toString(16)}`,
      };
    }
    if (length > payload.length) {
      return { ok: false, reason: `length ${length} > ${payload.length}` };
    }
    return {
      ok: true,
      command,
      length,
      offset,
      reserved: bytes[2],
      data: bytes.slice(HEADER_LEN, HEADER_LEN + length),
    };
  };

  const finish = (block) => {
    if (!block) return null;
    for (const written of block.written) {
      if (!written) return null;
    }
    return block.data;
  };

  // Reassemble the base (0x04) and active profile (0x05) blocks from replies.
  const summarize = (results) => {
    const blocks = { base: null, profile: null };
    for (const result of results) {
      if (!result.reply) continue;
      const key =
        result.reply.command === CMD_READ_BASE_BLOCK
          ? "base"
          : result.reply.command === CMD_READ_ACTIVE_PROFILE
            ? "profile"
            : null;
      if (!key) continue;
      if (!blocks[key]) {
        blocks[key] = { data: new Uint8Array(BLOCK_LEN), written: new Uint8Array(BLOCK_LEN) };
      }
      const { offset, data } = result.reply;
      if (offset + data.length > BLOCK_LEN) continue;
      blocks[key].data.set(data, offset);
      blocks[key].written.fill(1, offset, offset + data.length);
    }
    const base = finish(blocks.base);
    const profile = finish(blocks.profile);
    let battery = null;
    if (profile) {
      const raw = profile[BATTERY_INDEX];
      battery = { percent: raw & 0x7f, charging: (raw & 0x80) !== 0 };
    }
    return {
      answered: results.filter((result) => result.reply).length,
      base,
      profile,
      battery,
    };
  };

  const waitForReply = (command, length, offset, timeoutMs) =>
    new Promise((resolve) => {
      const waiter = { command, length, offset, resolve, timer: null };
      waiter.timer = setTimeout(() => {
        const index = waiters.indexOf(waiter);
        if (index >= 0) waiters.splice(index, 1);
        resolve(null);
      }, timeoutMs);
      waiters.push(waiter);
    });

  const onInputReport = (event) => {
    const bytes = toBytes(event.data);
    record("rx:inputreport", {
      reportId: event.reportId,
      length: bytes.length,
      data: hex(bytes),
    });
    const reply = parseReply(bytes);
    if (!reply.ok) return;
    const index = waiters.findIndex(
      (waiter) =>
        waiter.command === reply.command &&
        waiter.length === reply.length &&
        waiter.offset === reply.offset,
    );
    if (index < 0) return;
    const waiter = waiters.splice(index, 1)[0];
    clearTimeout(waiter.timer);
    waiter.resolve(reply);
  };

  const isGlwCollection = (candidate) =>
    Array.from(candidate.collections || []).some(
      (collection) => collection.usagePage === 0x01 && collection.usage === 0x00,
    );

  const chooseGlwDevice = (devices) => {
    const glw = devices.filter(isGlwCollection);
    if (glw.length === 1) return glw[0];
    if (glw.length === 0) {
      if (devices.length === 1) return devices[0];
      throw new Error("no 0001:0000 collection in the chooser result; pick the keyboard collection");
    }
    throw new Error(`multiple 0001:0000 collections (${glw.length}); connect one MCHOSE device only`);
  };

  // Only the 0001:0000 config collection is expected to answer GLW frames.
  // Pass { allCollections: true } if the chooser stays empty.
  const defaultFilters = [
    { vendorId: 0x3837, productId: 0x3033, usagePage: 0x0001, usage: 0x0000 },
    { vendorId: 0x3837, productId: 0x2020, usagePage: 0x0001, usage: 0x0000 },
  ];
  const wideFilters = [
    { vendorId: 0x3837, productId: 0x3033 },
    { vendorId: 0x3837, productId: 0x2020 },
  ];

  const connect = async (options = {}) => {
    const chosen = await navigator.hid.requestDevice({
      filters: options.allCollections ? wideFilters : defaultFilters,
    });
    if (!chosen || chosen.length === 0) {
      throw new Error("no HID device selected");
    }
    device = chooseGlwDevice(Array.from(chosen));
    if (!listenerAttached) {
      device.addEventListener("inputreport", onInputReport);
      listenerAttached = true;
    }
    if (!device.opened) {
      await device.open();
    }
    record("probe:device", {
      name: device.productName,
      vendorId: device.vendorId,
      productId: device.productId,
      collections: Array.from(device.collections || [], (collection) => ({
        usagePage: collection.usagePage,
        usage: collection.usage,
      })),
    });
    console.info(
      `[MCHOSE] probe device: ${device.productName} (${hexId(device.vendorId)}:${hexId(device.productId)})`,
    );
    return device;
  };

  const send = async (frame) => {
    if (transport !== "sendFeatureReport") {
      try {
        await device.sendReport(0, frame);
        transport = "sendReport";
        return;
      } catch (error) {
        record("probe:transport-fallback", { message: String(error) });
      }
    }
    await device.sendFeatureReport(0, frame);
    transport = "sendFeatureReport";
  };

  const run = async (timeoutMs = TIMEOUT_MS) => {
    if (!device) {
      throw new Error("call mchoseReadProbe.connect() first");
    }
    record("marker", { label: "probe:start" });
    const results = [];
    for (const spec of READ_REQUESTS) {
      const frame = buildRequest(spec.command, spec.length, spec.offset);
      const waiter = waitForReply(spec.command, spec.length, spec.offset, timeoutMs);
      // Record the request before sending so the log keeps tx -> rx order.
      record("tx:sendReport", { reportId: 0, length: frame.length, data: hex(frame) });
      await send(frame);
      const reply = await waiter;
      if (!reply) {
        record("probe:timeout", {
          command: spec.command,
          offset: spec.offset,
          length: spec.length,
          timeout_ms: timeoutMs,
        });
      }
      results.push({ ...spec, reply });
    }
    const summary = summarize(results);
    record("marker", { label: "probe:done" });
    console.info(
      `[MCHOSE] probe: ${summary.answered}/${READ_REQUESTS.length} replies via ${transport || "n/a"}`,
    );
    console.info(
      `[MCHOSE] base=${summary.base ? hex(summary.base) : "incomplete"} profile=${
        summary.profile ? hex(summary.profile) : "incomplete"
      } battery=${
        summary.battery
          ? `${summary.battery.percent}% charging=${summary.battery.charging}`
          : "n/a"
      }`,
    );
    return { results, summary };
  };

  const close = async () => {
    if (device && device.opened) {
      await device.close();
    }
    console.info("[MCHOSE] probe device closed");
  };

  const save = () => {
    const payload = {
      schema: "mchose-webhid-log/1",
      source: "tools/webhid-read-probe.js",
      captured_at: new Date().toISOString(),
      user_agent: navigator.userAgent,
      location: location.href,
      entries,
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    const stamp = new Date().toISOString().replace(/[:.]/g, "-");
    anchor.href = url;
    anchor.download = `mchose-webhid-probe-${stamp}.json`;
    anchor.style.display = "none";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    console.info(`[MCHOSE] saved ${entries.length} probe entries`);
    return payload;
  };

  const clear = () => {
    entries.length = 0;
    sequence = 0;
    console.info("[MCHOSE] probe log cleared");
  };

  window.mchoseReadProbe = {
    connect,
    run,
    save,
    clear,
    close,
    buildRequest,
    parseReply,
    summarize,
    dump: () => entries.slice(),
    get device() {
      return device;
    },
    get transport() {
      return transport;
    },
    get length() {
      return entries.length;
    },
  };

  console.info(
    "[MCHOSE] read probe installed. Use await mchoseReadProbe.connect(), then await mchoseReadProbe.run(), then mchoseReadProbe.save().",
  );
})();
