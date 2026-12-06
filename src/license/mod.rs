//! Access keys. A build with the cargo feature `licensed` opens and saves maps only while it holds a permit
//! the key server signed for this computer; without the feature none of it is compiled and every check here
//! is a constant `true`. How it works and what it does not stop: docs/LICENSE_DESIGN.md.

// shared with the key server, which uses the parts the editor does not
#[cfg(feature = "licensed")]
#[allow(dead_code)]
pub mod core;
#[cfg(feature = "licensed")]
mod gate;
#[cfg(feature = "licensed")]
pub use gate::*;

/// The editor may open maps and change them.
#[cfg(not(feature = "licensed"))]
#[inline(always)]
pub fn ok() -> bool {
    true
}

/// The open map may be written: always while access holds, and also after it ran out with that map open.
#[cfg(not(feature = "licensed"))]
#[inline(always)]
pub fn may_save() -> bool {
    true
}

/// This file may be written as a map now.
#[cfg(not(feature = "licensed"))]
#[inline(always)]
pub fn may_write(_target: &std::path::Path) -> bool {
    true
}
