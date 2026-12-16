#![forbid(unsafe_code)]
//! Shared, append-only viz-lang snapshots and checked proposals.
mod policy;
mod store;
pub use policy::{ChannelEdit, ComputeChoice, Mode, Patch};
pub use store::{Receipt, Snapshot, Store};
pub use viz_lang_compiler::prove;

mod visual_rules;
pub use visual_rules::{VisualEvidence, VisualRule, check_rules, device_plan};

mod artifacts;
pub use artifacts::{Artifact, BuildEvidence};
