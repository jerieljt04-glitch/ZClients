//! ZClients — one Mac app for many signed-in Zoho profiles.
//!
//! The app's core as a library: the native AppKit app (`src/main.rs`) and the
//! 3.0 Tauri + SolidJS app (`src-tauri/`) are both thin hosts around it. The
//! core reaches its window only through `shell`.

pub mod app;
pub mod apps;
pub mod cleanup;
pub mod db;
pub mod downloads;
pub mod keychain;
pub mod logins;
pub mod mailpick;
pub mod model;
pub mod picker;
pub mod policy;
pub mod preview;
pub mod privacy;
#[cfg(test)]
mod proptests;
pub mod scripts;
pub mod selftest;
pub mod session;
pub mod settings;
pub mod shell;
pub mod suggest;
pub mod switcher;
pub mod tabstate;
pub mod theme;
pub mod ui;
pub mod util;
pub mod web;
