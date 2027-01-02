//! Plugins: programs of others that turn files that BathynomOS does not read into games that
//! it does. Decisions are recorded in `docs/adr/0117-plugins-of-the-preparation-tool.md`.

mod chain;
mod manifest;
mod run;
mod store;
mod tree;

pub use chain::{Chain, ChainError, Made, NoChain, Proposal};
pub use manifest::{Asked, Kind, Manifest, ManifestError, PluginOption, Value};
pub use run::RunError;
pub use store::{PLUGIN_EXTENSION, Plugin, Plugins, StoreError};
pub use tree::TreeError;
