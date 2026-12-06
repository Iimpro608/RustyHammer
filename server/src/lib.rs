//! The standing shared-editing server: the editor's map document and shared-editing core, built without
//! the editor around them, plus what only a standing server has — accounts, its own certificate, a config
//! file and a console.

#[path = "../../src/doc.rs"]
pub mod doc;

pub mod collab;

/// What the shared sources ask of the editor's `app` module.
pub mod app {
    pub mod version {
        pub const ID: &str = env!("WF_BUILD_ID");
    }
}

pub mod accounts;
pub mod certs;
pub mod config;
pub mod inbox;

#[path = "../../src/license/core.rs"]
pub mod license_core;
pub mod license;
