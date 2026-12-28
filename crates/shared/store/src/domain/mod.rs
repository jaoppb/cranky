//! What is stored and under which rules, with no file and no thread.

pub mod backoff;
pub mod document;
mod error;
mod owner_name;
pub mod pending;
mod value;

pub(crate) use backoff::Backoff;
pub(crate) use document::{Change, Document, FileFault, MAX_FILE_BYTES};
pub use error::{OwnerNameError, StoreError};
pub use owner_name::OwnerName;
pub(crate) use pending::Pending;
pub use value::Value;
