#[cfg(feature = "binary")]
pub mod binary;
pub mod br;
pub mod cards;
pub mod cfr;
#[cfg(feature = "binary")]
pub mod checkpoint;
pub mod config;
pub mod evaluator;
pub mod fit;
pub mod game;
pub mod games;
pub mod icm;
pub mod iso;
pub mod nlhe;
pub mod query;
pub mod range;
pub mod report;
pub mod solution;
pub mod subsets;
pub mod telemetry;
pub mod terminal;
pub mod tree;

/// This engine build's version (`CARGO_PKG_VERSION`), as stamped into every solution.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
