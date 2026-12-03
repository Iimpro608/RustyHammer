//! The map's shared content in the editor: files things of the map need go to the server, files others
//! placed come from it into a pack of this editor. See `STATUS_content.md`.

use bevy::prelude::*;

use super::proto::ToClient;

/// A part frame from the server, straight from the connection's reader thread.
pub fn part_in(_body: Vec<u8>) {}

/// A content message from the server.
pub fn on_msg(_world: &mut World, _m: ToClient) {}
