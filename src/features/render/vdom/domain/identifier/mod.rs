//! Identifiers for VDOM nodes: per-build ids, script-given keys, positional paths, and the refs
//! that remember pointer interaction across renders.
pub mod node_key;
pub mod node_path;
pub mod node_ref;

pub(crate) use node_key::NodeId;
pub use node_key::NodeKey;
pub(crate) use node_path::{KeyedTree, resolve_segment};
pub use node_path::{NodePath, SurfaceSpace};
pub(crate) use node_ref::{AnchorSegment, InteractedNodes, InteractionContext, NodeRef};
