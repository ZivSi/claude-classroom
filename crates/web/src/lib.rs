//! The page of the plugin: the same room as in the desktop app, for a browser. `page.rs` decides what happens, `card.rs` what the card says,
//! `exports.rs` is what `plugin/page/room.js` calls. Built with `scripts/page.sh`.

// Outside of a browser, only the tests use them.
#![cfg_attr(not(target_family = "wasm"), allow(dead_code))]

mod card;
#[cfg(target_family = "wasm")]
mod exports;
mod page;
