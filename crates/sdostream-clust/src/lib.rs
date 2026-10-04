//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! Per-observer cutoffs from nearest lists: `graph_cutoff` (χ-th active, clustering DFS) and
//! `model_density` (x-th any observer, complementarity). Plus `zeta` mix / global median, DFS
//! components (kept only if size ≥ `e`), semantic labels (Algorithm 3.5), and L_ω updates with
//! batch age. χ input is a single `f64`: proportion in `(0, 1]` → `max(3, ⌊chi · k⌋)`,
//! or absolute integer rank `≥ 3`.
//!
//! Complementarity weights are optional and independent:
//! sampling (`w(p)`, default on) vs observe hits (`w(o)`, default off):
//! `w = max_weight · tanh(γ · min d/model_density)` with
//! `γ = artanh(1/max_weight) / neutral_ratio`.
//!
//! Reference: dSalmon `SDOcluststream.h` (`hasEdge` / `DFS` / `DetermineColor` / `predict_impl`).

mod batch;
mod complementarity;
mod config;
mod cutoff;
mod error;
mod label;
pub mod learn;
mod model;
pub mod pipeline;
mod stream;

pub use batch::{ClustStepOutcome, UNASSIGNED_LABEL};
pub use config::SdoStreamClustConfig;
pub use error::{Result, SdoStreamClustError};
pub use learn::{learn, learn_point};
pub use model::{ObserverScatterPoint, SdoStreamClustModel};
pub use pipeline::{process, process_point, PhaseTimings, StreamSession};
pub use sdo::ObserverIndex;
pub use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStreamConfig, StreamBatchMode,
};
pub use stream::SdoStreamClust;
