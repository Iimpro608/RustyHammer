//! Several people editing one map at once: one server holds the map and decides, editors connect to it
//! over plain TCP (LAN, Hamachi and the like, or a forwarded port). See `STATUS_collab.md` for the design.

pub mod client;
pub mod headless;
pub mod history;
pub mod proto;
pub mod room;
pub mod server;
pub mod sha;
pub mod tls;

pub use client::active;
