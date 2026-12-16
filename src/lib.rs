#![forbid(unsafe_code)]
//! Shared, append-only viz-lang snapshots and checked proposals.
mod policy;
mod store;
pub use policy::{AssertionEdits, ChannelEdit, ComputeChoice, Mode, Patch, StudioGuard};
pub use store::{CheckedReview, Receipt, Snapshot, Store, VisualChanges};
pub use viz_lang_compiler::prove;

mod visual_rules;
pub use visual_rules::{
    CameraFrame, CameraHitExtent, CartesianRectangle, CartesianSelection, ChartFrame,
    DatasetOrigin, DatasetProvenance, ExpectedAxisRange, ExpectedPoint, HitExtent, MAX_PNG_BYTES,
    PixelComparison, PixelEvidence, SceneFrame, VisualEvidence, VisualRule, check_rules,
    compare_pngs, device_plan, fixture_review, visual_dataset_hash,
};

mod artifacts;
pub use artifacts::{Artifact, BuildEvidence, ReviewArtifact};

pub mod architecture;
pub mod replay;

pub mod multiview;
