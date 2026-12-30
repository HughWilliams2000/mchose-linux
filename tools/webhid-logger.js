/*
 * MCHOSE Linux — WebHID capture logger
 * SPDX-License-Identifier: GPL-3.0-or-later
 *
 * Paste this file into Chrome DevTools while the official MCHOSE WebHID page
 * is open, then connect the keyboard. The logger only observes WebHID calls;
 * it does not change reports or send commands.
 *
 * Usage from the console:
 *   mchoseHid.mark("lighting brightness 100 -> 50")
 *   mchoseHid.dump()
 *   mchoseHid.save()
 *   mchoseHid.clear()
 */
(() => {
  "use strict";

  if (window.__MCHOSE_HID_LOGGER__) {
    console.warn("[MCHOSE] logger already installed");
    return;
  }
  if (!navigator.hid) {
    console.warn("[MCHOSE] navigator.hid is unavailable; use a Chromium browser with WebHID");
    return;
  }

  window.__MCHOSE_HID_LOGGER__ = true;

  const startedAt = performance.now();
  const entries = [];
  let sequence = 0;

  const toBytes = (value) => {
    if (value instanceof DataView) {
      return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
    }
    if (value instanceof ArrayBuffer) {
      return new Uint8Array(value);
    }
    return new Uint8Array(value);
  };

  const hex = (value) => {
    if (value === undefined || value === null) return undefined;
    return Array.from(toBytes(value), (byte) => byte.toString(16).padStart(2, "0")).join(" ");
  };

  const deviceInfo = (device) => ({
    vendorId: device.vendorId,
    productId: device.productId,
    productName: device.productName,
    collections: Array.from(device.collections || [], (collection) => ({
      usagePage: collection.usagePage,
      usage: collection.usage,
      inputReports: Array.from(collection.inputReports || []),
      outputReports: Array.from(collection.outputReports || []),
      featureReports: Array.from(collection.featureReports || []),
    })),
  });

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

  const mark = (label) => {
    const entry = record("marker", { label: String(label) });
    console.info(
      `[MCHOSE] marker #${entry.seq}: ${entry.label} (${entries.length} entries, ${entry.elapsed_ms} ms elapsed)`,
    );
    return entry;
  };

  const attachInputLogging = (device) => {
    if (!device || typeof device.addEventListener !== "function") return;
    if (device.__mchoseInputLoggerAttached) return;
    device.__mchoseInputLoggerAttached = true;

    device.addEventListener("inputreport", (event) => {
      try {
        const report = toBytes(event.data);
        record("rx:inputreport", {
          reportId: event.reportId,
          length: report.length,
          data: hex(report),
          vendorId: device.vendorId,
          productId: device.productId,
        });
      } catch (error) {
        // Logging must never break the official page's event handler.
        try {
          record("logger:error", { message: String(error) });
        } catch (_) {
          // Ignore a failure in the logger itself.
        }
      }
    });

    try {
      record("device:attached", deviceInfo(device));
    } catch (_) {
      // Device metadata is optional; input logging remains attached.
    }
  };

  const wrapMethod = (name) => {
    const original = HIDDevice.prototype[name];
    if (typeof original !== "function" || original.__mchoseWrapped) return;

    const wrapped = function (...args) {
      // Attach the `inputreport` listener to the device that is actually in
      // use. When the logger is installed before the user picks a device,
      // `getDevices()` at install time is still empty and `requestDevice()`
      // does not emit a `connect` event, so the earlier capture recorded `tx`
      // frames while the device's replies were never observed. Attaching here
      // also runs before the first send, so the first reply is captured too.
      try {
        attachInputLogging(this);
      } catch (_) {
        // Never break the official page's WebHID call.
      }

      try {
        if (name === "receiveFeatureReport") {
          record(`tx:${name}`, {
            reportId: args[0],
            vendorId: this.vendorId,
            productId: this.productId,
          });
        } else {
          const bytes = args[1] === undefined ? new Uint8Array(0) : toBytes(args[1]);
          record(`tx:${name}`, {
            reportId: args[0],
            length: bytes.length,
            data: hex(bytes),
            vendorId: this.vendorId,
            productId: this.productId,
          });
        }
      } catch (error) {
        try {
          record("logger:error", { message: String(error) });
        } catch (_) {
          // Ignore a failure in the logger itself.
        }
      }

      const result = Reflect.apply(original, this, args);

      // A rejected call is the most common reason a capture has `tx` entries
      // but no `rx` at all (for example `InvalidStateError` when the device is
      // still busy). Record it so the dump alone tells why nothing came back.
      // The observer is attached to the original promise, so the page still
      // receives the same promise it would have received anyway.
      if (result && typeof result.then === "function") {
        result.then(undefined, (error) => {
          try {
            const message = String(error);
            console.warn(`[MCHOSE] ${name} rejected: ${message}`);
            record("logger:tx-rejected", {
              method: name,
              reportId: args[0],
              message,
              vendorId: this.vendorId,
              productId: this.productId,
            });
          } catch (_) {
            // Logging must never break the official page's event handler.
          }
        });
      }

      if (name === "receiveFeatureReport" && result && typeof result.then === "function") {
        return result.then((value) => {
          try {
            const bytes = toBytes(value);
            record("rx:featurereport", {
              reportId: args[0],
              length: bytes.length,
              data: hex(bytes),
              vendorId: this.vendorId,
              productId: this.productId,
            });
          } catch (error) {
            try {
              record("logger:error", { message: String(error) });
            } catch (_) {
              // Ignore a failure in the logger itself.
            }
          }
          return value;
        });
      }

      return result;
    };

    wrapped.__mchoseWrapped = true;
    HIDDevice.prototype[name] = wrapped;
  };

  // `open()` is chained here as well: the official page opens the same device
  // from two places (device card + state read) and one of those calls rejects
  // with `InvalidStateError`, which is exactly what a "tx but no rx" capture
  // needs to show. The original promise is returned unchanged.
  const wrapOpen = () => {
    const original = HIDDevice.prototype.open;
    if (typeof original !== "function" || original.__mchoseWrapped) return;

    const wrapped = function (...args) {
      try {
        attachInputLogging(this);
      } catch (_) {
        // Never break the official page's WebHID call.
      }

      const result = Reflect.apply(original, this, args);

      if (result && typeof result.then === "function") {
        result.then(undefined, (error) => {
          try {
            const message = String(error);
            console.warn(`[MCHOSE] open rejected: ${message}`);
            record("logger:open-rejected", {
              message,
              vendorId: this.vendorId,
              productId: this.productId,
            });
          } catch (_) {
            // Logging must never break the official page's call.
          }
        });
      }

      return result;
    };

    wrapped.__mchoseWrapped = true;
    HIDDevice.prototype.open = wrapped;
  };

  // The page obtains its device from `navigator.hid.requestDevice()`. Attach
  // input logging as soon as that resolves so replies are captured even if the
  // page never calls a report method on that object. The original promise is
  // returned unchanged.
  const wrapRequestDevice = () => {
    const proto = navigator.hid && Object.getPrototypeOf(navigator.hid);
    if (!proto || typeof proto.requestDevice !== "function") return;
    const original = proto.requestDevice;
    if (original.__mchoseWrapped) return;

    const wrapped = function (...args) {
      const result = Reflect.apply(original, this, args);

      if (result && typeof result.then === "function") {
        result.then(
          (devices) => {
            try {
              for (const device of devices || []) attachInputLogging(device);
            } catch (_) {
              // Attaching input logging is best-effort.
            }
          },
          () => {
            // The chooser was dismissed or denied; nothing to capture.
          },
        );
      }

      return result;
    };

    wrapped.__mchoseWrapped = true;
    try {
      proto.requestDevice = wrapped;
    } catch (_) {
      // A non-writable prototype entry is not fatal; the other hooks remain.
    }
  };

  wrapMethod("sendReport");
  wrapMethod("sendFeatureReport");
  wrapMethod("receiveFeatureReport");
  wrapOpen();
  wrapRequestDevice();

  navigator.hid.addEventListener("connect", (event) => {
    try {
      record("device:connect", deviceInfo(event.device));
    } catch (_) {
      // Connection logging is best-effort.
    }
    attachInputLogging(event.device);
  });

  navigator.hid.addEventListener("disconnect", (event) => {
    try {
      record("device:disconnect", deviceInfo(event.device));
    } catch (_) {
      // Disconnection logging is best-effort.
    }
  });

  navigator.hid
    .getDevices()
    .then((devices) => {
      for (const device of devices) attachInputLogging(device);
    })
    .catch((error) => {
      record("logger:error", { message: String(error) });
    });

  const dump = () => entries.slice();

  const save = () => {
    const payload = {
      schema: "mchose-webhid-log/1",
      captured_at: new Date().toISOString(),
      user_agent: navigator.userAgent,
      location: location.href,
      entries,
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    const stamp = new Date().toISOString().replace(/[:.]/g, "-");
    anchor.href = url;
    anchor.download = `mchose-webhid-${stamp}.json`;
    anchor.style.display = "none";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    console.info(`[MCHOSE] saved ${entries.length} entries`);
    return payload;
  };

  const clear = () => {
    entries.length = 0;
    sequence = 0;
    console.info("[MCHOSE] log cleared");
  };

  window.mchoseHid = {
    mark,
    dump,
    save,
    clear,
    get length() {
      return entries.length;
    },
  };

  console.info(
    "[MCHOSE] WebHID logger installed. Use mchoseHid.mark('action'), mchoseHid.save(), or mchoseHid.dump().",
  );
})();
