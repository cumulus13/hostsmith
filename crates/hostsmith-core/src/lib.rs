//! Hostsmith core: hosts file model, platform helpers and shared API types.

pub mod api;
pub mod hosts;
pub mod platform;

pub use hosts::{is_valid_hostname, revision, Entry, HostsError, HostsFile};
