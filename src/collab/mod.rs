//! Several people editing one map at once: one server holds the map and decides, editors connect to it
//! over TCP for rooms and TLS for accounts. See `STATUS_collab.md` and `STATUS_server.md`.

pub mod client;
pub mod content;
pub mod headless;
pub mod heads;
pub mod history;
pub mod proto;
pub mod room;
pub mod server;
pub mod srvwin;
mod srvui;
pub mod sha;
pub mod store;
pub mod tls;

pub use client::active;
