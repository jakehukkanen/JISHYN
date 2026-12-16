//! Opt-in Tier 1 `pluginchamber` UI Inspector client and Vizia entity-tree walker.
//!
//! Compiled completely out of default/release builds (`#[cfg(feature = "ui-inspector")]`).
//! When `PLUGINCHAMBER_INSPECTOR_SOCK` is set and an editor opens inside an X11 parent window,
//! connects to the host's Unix domain socket, sends `Hello`, and services pull-on-demand
//! `DumpTree` requests on the 60 Hz UI frame sync tick.

mod transport;
mod tree;

pub use transport::InspectorClient;
pub use tree::{CustomClassifier, CustomNodeInfo, dump_vizia_tree};
