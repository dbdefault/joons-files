//! JOONS 3.0 - JOONS Files 261218
//!
//! General file module. Pure external CLI programs do the work
//! (ripgrep, fd, eza, bat, dust/gdu, rclone, sd, trash-cli,
//! difftastic, czkawka, 7-Zip/zstd); this module only calls them
//! and returns their output unchanged. No resident index, no
//! sorting, filtering or judging of results. Obsidian vault
//! search, wiki digest and format conversion belong to
//! joons-obsidian, not here.

pub mod mcp;
pub mod tools;

pub const PRODUCT: &str = "JOONS 3.0";
pub const MODULE: &str = "JOONS Files 261218";
pub const REVISION: &str = "261218";
pub const SCHEMA_VERSION: u32 = 1;
pub const BUILD_COMMIT: &str = env!("JOONS_BUILD_COMMIT");
