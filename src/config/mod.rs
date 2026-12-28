//! The only module that will read or write wallr's configuration file,
//! `~/.config/wallr/config.yaml`.
//!
//! Empty until issue #8. It is kept apart from [`crate::wallr`] because saving
//! is a separate, explicit action: nothing that talks to the daemon may write
//! the file.
