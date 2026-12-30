//! Offline hostnames with exact Tranco positions and Chrome UX Report popularity bands.
//! Queries only need the immutable packed index and a small lookup directory.
#![forbid(unsafe_code)]
pub mod build;
mod format;
pub mod source;
pub use format::{Signals, BANDS, MAX_FILE};
mod codebook;
mod index;
mod order;
pub use index::{load, Index};
mod search;
pub use search::{Hit, Page, Sort};
mod query;
pub use query::{Answer, Mode};
