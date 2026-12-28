//! The wallpaper files on disk: finding them, their thumbnails, and the user's
//! folders and favourites.
//!
//! wallr has no library of its own, see `docs/wallr-gaps.md`. Everything here
//! blocks, so call it off the main loop. `wallr/config.yaml` is never touched:
//! that is [`crate::config`]'s file.

mod scan;
mod settings;
mod thumbnail;

pub(crate) use scan::{Scan, default_folder, scan};
pub(crate) use settings::{Settings, settings_path};
pub(crate) use thumbnail::{Thumbnail, thumbnail};
