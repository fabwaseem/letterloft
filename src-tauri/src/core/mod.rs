// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Everything that understands mail. Nothing here knows about windows or databases.
pub mod danger;
pub mod dates;
pub mod eml;
pub mod extract;
pub mod flow;
pub mod html;
pub mod mail;
pub mod mapi;
pub mod mbox;
pub mod msg;
pub mod names;
pub mod paper;
pub mod pst;
pub mod query;
pub mod quotes;
pub mod rfc822;
pub mod rtf;
pub mod source;
pub mod tnef;
