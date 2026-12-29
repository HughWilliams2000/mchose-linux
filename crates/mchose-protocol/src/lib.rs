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
//! The frame layout is a **hypothesis backed by public community notes** for
//! the K99 V3 (`3837:3033`, keyboard collection `0001:0000`). This project has
//! not captured the device itself yet, so every claim below is B/C level until
//! the first real-device capture. Nothing in this crate opens `/dev/hidraw*`,
//! and no write, reset, firmware or OTA command is implemented on purpose.

pub mod frame;
pub mod glw;
pub mod mock;
pub mod replay;
pub mod transport;
