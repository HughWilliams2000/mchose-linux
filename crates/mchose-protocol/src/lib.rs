// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol layer for MCHOSE devices.
//!
//! Only the *read-only* GLW command subset documented in
//! `docs/02-protocol-capture-plan.md` lives here: the frame codec
//! ([`frame`]), the two read commands and their block layout ([`glw`]), the
//! transport abstraction ([`transport`]) and an in-memory simulator
//! ([`mock`]).
//!
//! # Evidence level
//!
//! The read path (`0x04`, `0x05`) is **A-level read evidence**: on 2026-12-29 the
//! project captured a real K99 V3 2.4G receiver (`3837:3033`, keyboard
//! collection `0001:0000`) with Chrome WebHID and `tools/webhid-read-probe.js`;
//! all four requests were answered, every checksum verified and the profile
//! block reported 75 % battery at offset 32. The capture also showed that the
//! header is 8 bytes long (byte 7 is reserved `0x00`) and the data area holds
//! 56 bytes, see [`frame`]. Everything beyond `0x04`/`0x05` is still only a
//! community-notes hypothesis. Nothing in this crate opens `/dev/hidraw*`, and
//! no write, reset, firmware or OTA command is implemented on purpose.

pub mod frame;
pub mod glw;
pub mod mock;
pub mod replay;
pub mod transport;
