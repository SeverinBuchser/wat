//! wat's Plugin for yap, which shows a Round as a Card (ADR 0006): the Backend yap runs beside
//! each Card, and the folder that installs it.

mod backend;
mod files;

pub use backend::{CardError, run_backend};
pub use files::{write_plugin, yap_lists_plugin};
