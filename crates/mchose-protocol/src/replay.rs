// SPDX-License-Identifier: GPL-3.0-or-later

//! Replay a `tools/webhid-logger.js` dump as GLW tx/rx frame pairs.
//!
//! The logger records every `sendReport` call and every input report, which
//! includes ordinary typing. Anything that does not decode as a GLW frame is
//! skipped instead of guessed at, so a normal typing session around a probe
//! does not break the replay. The dump itself is maintainer-local: it contains
//! the device serial and must never be committed.

use crate::frame::{Frame, FrameError, REPORT_LEN};
use crate::glw::{BLOCK_LEN, CMD_READ_ACTIVE_PROFILE, CMD_READ_BASE_BLOCK};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Top level shape written by `mchoseHid.save()`.
#[derive(Debug, Clone, Deserialize)]
pub struct LogFile {
    /// Logger schema, expected to be `mchose-webhid-log/1`.
    pub schema: String,
    /// Recorded events in order.
    #[serde(default)]
    pub entries: Vec<LogEntry>,
}

/// One logged event. Only the fields the replay needs are kept.
#[derive(Debug, Clone, Deserialize)]
pub struct LogEntry {
    /// Event name, e.g. `tx:sendReport` or `rx:inputreport`.
    pub event: String,
    /// Hex string of the report bytes, when the event carries one.
    #[serde(default)]
    pub data: Option<String>,
}

/// A request and the reply that answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    /// Frame written by the vendor page.
    pub request: Frame,
    /// Reply captured afterwards, if any.
    pub reply: Option<Frame>,
}

/// Blocks reassembled from the logged replies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoggedBlocks {
    /// Base block (`0x04`), when every byte was captured.
    pub base: Option<[u8; BLOCK_LEN]>,
    /// Active profile block (`0x05`), when every byte was captured.
    pub profile: Option<[u8; BLOCK_LEN]>,
}

/// Decode one logged hex string into a frame.
///
/// A 65-byte report with a leading `0x00` report-ID byte is accepted as well:
/// that is the shape `hidapi` dumps from Windows use.
pub fn decode_logged_report(data: &str) -> Option<Frame> {
    let bytes = parse_hex(data)?;
    decode_report_bytes(&bytes).ok()
}

/// Decode raw report bytes, tolerating one leading `0x00` report-ID byte.
pub fn decode_report_bytes(bytes: &[u8]) -> Result<Frame, FrameError> {
    if bytes.len() == REPORT_LEN + 1 && bytes[0] == 0x00 {
        return Frame::decode(&bytes[1..]);
    }
    Frame::decode(bytes)
}

/// Pair `tx:sendReport` entries with the `rx:inputreport` reply that follows.
///
/// Reports that are not GLW frames — normal keyboard input, for example — are
/// skipped. Nothing is invented: a request without a captured reply keeps
/// `reply: None`.
pub fn exchanges(log: &LogFile) -> Vec<Exchange> {
    let mut exchanges = Vec::new();
    let mut pending: Option<Frame> = None;

    for entry in &log.entries {
        match entry.event.as_str() {
            "tx:sendReport" => {
                if let Some(request) = entry.data.as_deref().and_then(decoded) {
                    if let Some(previous) = pending.replace(request) {
                        exchanges.push(Exchange {
                            request: previous,
                            reply: None,
                        });
                    }
                }
            }
            "rx:inputreport" => {
                let Some(reply) = entry.data.as_deref().and_then(decoded) else {
                    continue;
                };
                if !reply.is_reply() {
                    continue;
                }
                if let Some(request) = pending.as_ref() {
                    if request.command() == reply.command() {
                        if let Some(request) = pending.take() {
                            exchanges.push(Exchange {
                                request,
                                reply: Some(reply),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(request) = pending {
        exchanges.push(Exchange {
            request,
            reply: None,
        });
    }

    exchanges
}

/// Reassemble the base and active profile blocks from the captured replies.
pub fn blocks(exchanges: &[Exchange]) -> LoggedBlocks {
    let mut base = BlockBuilder::default();
    let mut profile = BlockBuilder::default();

    for exchange in exchanges {
        let Some(reply) = exchange.reply else {
            continue;
        };
        let builder = match reply.command() {
            CMD_READ_BASE_BLOCK => &mut base,
            CMD_READ_ACTIVE_PROFILE => &mut profile,
            _ => continue,
        };
        builder.write(reply.offset() as usize, reply.data());
    }

    LoggedBlocks {
        base: base.finish(),
        profile: profile.finish(),
    }
}

/// Every decodable device reply in the log, in order, paired or not.
///
/// [`exchanges`] only pairs a reply with the request directly before it. That
/// fits the read-only probe, which sends one request and waits, but not the
/// vendor page: it sends `0xf1` (read) and `0xf2` (write) back to back, so the
/// reply to the read arrives while the write is still the pending request and
/// would be dropped. The reply bytes are the evidence, so they are collected
/// here without inventing a request for them.
pub fn replies(log: &LogFile) -> Vec<Frame> {
    log.entries
        .iter()
        .filter(|entry| entry.event == "rx:inputreport")
        .filter_map(|entry| entry.data.as_deref().and_then(decoded))
        .filter(|frame| frame.is_reply())
        .collect()
}

/// Device replies grouped by command byte, ordered by command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyGroup {
    /// Command byte of the reply frames, e.g. `0x03`.
    pub command: u8,
    /// Number of reply frames with this command.
    pub frames: usize,
    /// Distinct offsets those frames answer, ascending.
    pub offsets: Vec<u16>,
}

/// Group reply frames by command byte.
///
/// This is the "what did the vendor page actually get back" view: session A of
/// the vendor page uses commands (`0x03`, `0xf1`, `0xf2`, `0xa9`) that the
/// project does not send, and their replies must stay visible even though only
/// `0x04`/`0x05` are implemented.
pub fn reply_groups(frames: &[Frame]) -> Vec<ReplyGroup> {
    let mut by_command: BTreeMap<u8, (usize, BTreeSet<u16>)> = BTreeMap::new();
    for frame in frames {
        let entry = by_command.entry(frame.command()).or_default();
        entry.0 += 1;
        entry.1.insert(frame.offset());
    }
    by_command
        .into_iter()
        .map(|(command, (frames, offsets))| ReplyGroup {
            command,
            frames,
            offsets: offsets.into_iter().collect(),
        })
        .collect()
}

fn decoded(hex: &str) -> Option<Frame> {
    decode_logged_report(hex)
}

fn parse_hex(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for token in text.split_whitespace() {
        if token.len() != 2 {
            return None;
        }
        bytes.push(u8::from_str_radix(token, 16).ok()?);
    }
    Some(bytes)
}

struct BlockBuilder {
    block: [u8; BLOCK_LEN],
    written: [bool; BLOCK_LEN],
}

impl Default for BlockBuilder {
    fn default() -> Self {
        Self {
            block: [0u8; BLOCK_LEN],
            written: [false; BLOCK_LEN],
        }
    }
}

impl BlockBuilder {
    fn write(&mut self, offset: usize, data: &[u8]) {
        let Some(end) = offset.checked_add(data.len()) else {
            return;
        };
        if end > BLOCK_LEN {
            return;
        }
        self.block[offset..end].copy_from_slice(data);
        self.written[offset..end].fill(true);
    }

    fn finish(self) -> Option<[u8; BLOCK_LEN]> {
        self.written.iter().all(|byte| *byte).then_some(self.block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glw::parse_battery;
    use crate::mock::MockGlwDevice;
    use crate::transport::exchange;
    use std::time::Duration;

    const TIMEOUT: Duration = Duration::from_millis(50);

    fn hex_of(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Build a logger dump by probing a mock device, so the frame bytes
    /// (including checksums) come from the encoder under test. A marker and
    /// ordinary typing reports are mixed in to prove they are skipped.
    fn synthetic_log() -> (LogFile, [u8; BLOCK_LEN], [u8; BLOCK_LEN]) {
        let mut device = MockGlwDevice::new();
        device.set_battery(77, true);
        let mut entries = vec![LogEntry {
            event: "marker".to_owned(),
            data: None,
        }];

        for command in [CMD_READ_BASE_BLOCK, CMD_READ_ACTIVE_PROFILE] {
            for (offset, length) in [(0u16, 56u8), (56, 8)] {
                let request = Frame::request(command, length, offset).expect("request");
                let reply = exchange(&mut device, &request, TIMEOUT).expect("reply");
                entries.push(LogEntry {
                    event: "tx:sendReport".to_owned(),
                    data: Some(hex_of(&request.encode())),
                });
                entries.push(LogEntry {
                    event: "rx:inputreport".to_owned(),
                    data: Some(hex_of(&[0u8; 8])),
                });
                entries.push(LogEntry {
                    event: "rx:inputreport".to_owned(),
                    data: Some(hex_of(&reply.encode())),
                });
            }
        }

        let base: [u8; BLOCK_LEN] = device.base_block().try_into().expect("base block");
        let profile: [u8; BLOCK_LEN] = device.profile_block().try_into().expect("profile block");
        (
            LogFile {
                schema: "mchose-webhid-log/1".to_owned(),
                entries,
            },
            base,
            profile,
        )
    }

    #[test]
    fn pairs_logged_exchanges_and_skips_typing() {
        let (log, _, _) = synthetic_log();
        let pairs = exchanges(&log);
        assert_eq!(pairs.len(), 4);
        assert!(pairs.iter().all(|pair| pair.reply.is_some()));
        assert_eq!(pairs[0].request.command(), CMD_READ_BASE_BLOCK);
        assert_eq!(pairs[2].request.command(), CMD_READ_ACTIVE_PROFILE);
    }

    #[test]
    fn reassembles_blocks_from_logged_replies() {
        let (log, base, profile) = synthetic_log();
        let blocks = blocks(&exchanges(&log));
        assert_eq!(blocks.base, Some(base));
        assert_eq!(blocks.profile, Some(profile));
        let battery = parse_battery(&blocks.profile.expect("profile block"));
        assert_eq!(
            battery.map(|status| (status.percent, status.charging)),
            Some((77, true))
        );
    }

    #[test]
    fn accepts_the_logger_json_shape() {
        let (log, _, _) = synthetic_log();
        let entries: Vec<_> = log
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                serde_json::json!({
                    "seq": index + 1,
                    "timestamp": "2026-12-29T00:00:00.000Z",
                    "elapsed_ms": index,
                    "event": entry.event,
                    "data": entry.data,
                })
            })
            .collect();
        let document = serde_json::json!({
            "schema": "mchose-webhid-log/1",
            "captured_at": "2026-12-29T00:00:00.000Z",
            "user_agent": "synthetic",
            "location": "https://example.invalid/",
            "entries": entries,
        });

        let parsed: LogFile = serde_json::from_value(document).expect("log file");
        assert_eq!(exchanges(&parsed).len(), 4);
    }

    #[test]
    fn incomplete_capture_yields_no_block() {
        let (log, _, _) = synthetic_log();
        // Marker, first request, typing report, first reply: only 56 of the 64
        // base-block bytes were captured.
        let partial = LogFile {
            schema: log.schema.clone(),
            entries: log.entries[..4].to_vec(),
        };
        let blocks = blocks(&exchanges(&partial));
        assert_eq!(blocks.base, None);
        assert_eq!(blocks.profile, None);
    }

    #[test]
    fn accepts_a_leading_report_id_zero_byte() {
        let frame = Frame::request(CMD_READ_BASE_BLOCK, 56, 0).expect("request");
        let mut bytes = vec![0x00];
        bytes.extend_from_slice(&frame.encode());
        assert_eq!(decode_report_bytes(&bytes).expect("frame"), frame);
    }

    /// The vendor page interleaves a read (`0xf1`) and a write (`0xf2`), so the
    /// read reply arrives while the write is still the pending request. The
    /// pairing loop drops that reply; `replies`/`reply_groups` keep it, because
    /// those frames are the evidence session A is run for.
    #[test]
    fn replies_keep_frames_the_pairing_loop_drops() {
        let read = Frame::request(0xf1, 56, 616).expect("request");
        let write = Frame::request(0xf2, 56, 616).expect("request");
        let read_reply = Frame::reply(0xf1, 56, 616, &[0x11; 56]).expect("reply");
        let info_reply = Frame::reply(0x03, 56, 0, &[0x22; 56]).expect("reply");
        let entries = vec![
            LogEntry {
                event: "tx:sendReport".to_owned(),
                data: Some(hex_of(&read.encode())),
            },
            LogEntry {
                event: "tx:sendReport".to_owned(),
                data: Some(hex_of(&write.encode())),
            },
            LogEntry {
                event: "rx:inputreport".to_owned(),
                data: Some(hex_of(&[0u8; 8])),
            },
            LogEntry {
                event: "rx:inputreport".to_owned(),
                data: Some(hex_of(&read_reply.encode())),
            },
            LogEntry {
                event: "rx:inputreport".to_owned(),
                data: Some(hex_of(&info_reply.encode())),
            },
        ];
        let log = LogFile {
            schema: "mchose-webhid-log/1".to_owned(),
            entries,
        };

        assert!(exchanges(&log)
            .iter()
            .all(|exchange| exchange.reply.is_none()));

        let frames = replies(&log);
        assert_eq!(frames.len(), 2);
        assert_eq!(
            reply_groups(&frames),
            vec![
                ReplyGroup {
                    command: 0x03,
                    frames: 1,
                    offsets: vec![0],
                },
                ReplyGroup {
                    command: 0xf1,
                    frames: 1,
                    offsets: vec![616],
                },
            ]
        );
    }

    #[test]
    fn reply_groups_merge_repeated_reads_of_the_same_command() {
        let frames: Vec<Frame> = [56u16, 0, 56]
            .into_iter()
            .map(|offset| {
                Frame::reply(CMD_READ_ACTIVE_PROFILE, 8, offset, &[0x10; 8]).expect("reply")
            })
            .collect();
        assert_eq!(
            reply_groups(&frames),
            vec![ReplyGroup {
                command: CMD_READ_ACTIVE_PROFILE,
                frames: 3,
                offsets: vec![0, 56],
            }]
        );
    }
}
