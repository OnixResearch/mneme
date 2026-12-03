//! Constant-Potts-Model parameters, resolution presets, and graph inputs.

/// Hard upper bound on Leiden outer aggregation iterations.
pub const MAX_LEIDEN_ITERS: u32 = 16;
/// Hard upper bound on local node moves per iteration.
pub const MAX_LOCAL_MOVES: u32 = 4_096;

/// Coarse CPM resolution (`gamma = 0.10`).
pub const CPM_GAMMA_COARSE: f64 = 0.1;
/// Balanced default CPM resolution (`gamma = 0.25`).
pub const CPM_GAMMA_BALANCED: f64 = 0.25;
/// Fine-grained CPM resolution (`gamma = 0.50`).
pub const CPM_GAMMA_FINE: f64 = 0.5;

/// Edge weight for accepted edges across all filters.
pub const WEIGHT_ACCEPTED: f64 = 1.0;
/// Edge weight for proposed edges when viewing `ProposedOnly`.
pub const WEIGHT_PROPOSED_ONLY: f64 = 0.35;
/// Zero weight for non-promoting / excluded edges.
pub const WEIGHT_ZERO: f64 = 0.0;

/// Declares each resolution together with its UI label and numeric CPM gamma,
/// so a new preset cannot be added without the parameters it needs.
macro_rules! define_cpm_resolution {
    (
        $(
            $(#[$variant_meta:meta])*
            $variant:ident => ($label:literal, $gamma:expr)
        ),+ $(,)?
    ) => {
        /// Tunable Constant-Potts-Model resolution parameter `gamma in {0.1, 0.25, 0.5}`.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum CpmResolution {
            $(
                $(#[$variant_meta])*
                $variant,
            )+
        }

        #[derive(Clone, Copy)]
        struct ResolutionPreset {
            label: &'static str,
            gamma: f64,
        }

        const RESOLUTION_PRESET_COUNT: usize = [$(stringify!($variant)),+].len();
        const RESOLUTION_PRESETS: [ResolutionPreset; RESOLUTION_PRESET_COUNT] = [
            $(
                ResolutionPreset {
                    label: $label,
                    gamma: $gamma,
                },
            )+
        ];

        impl CpmResolution {
            /// Numeric CPM resolution `gamma`.
            pub const fn gamma(self) -> f64 {
                self.preset().gamma
            }

            /// Canonical lowercase label for UI controls and diagnostics.
            pub const fn label(self) -> &'static str {
                self.preset().label
            }

            const fn preset(self) -> ResolutionPreset {
                RESOLUTION_PRESETS[self as usize]
            }
        }
    };
}

define_cpm_resolution! {
    /// Coarse communities (`gamma = 0.10`).
    Coarse => ("coarse (0.10)", CPM_GAMMA_COARSE),
    /// Balanced default communities (`gamma = 0.25`).
    #[default]
    Balanced => ("balanced (0.25)", CPM_GAMMA_BALANCED),
    /// Tight fine-grained communities (`gamma = 0.50`).
    Fine => ("fine (0.50)", CPM_GAMMA_FINE),
}

/// One undirected weighted edge supplied to Leiden community detection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightedEdge {
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub weight: f64,
}

/// Deterministic community partition produced by CPM Leiden.
#[derive(Clone, Debug, PartialEq)]
pub struct Partition {
    /// Communities ordered by size descending, then smallest member `RecordId`
    /// ascending; each community's members are sorted by `RecordId` ascending.
    pub communities: Vec<Vec<mneme_core::RecordId>>,
    /// Mapping from canonical `RecordId` to its index in `communities`.
    pub membership: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    /// Final Constant Potts Model objective `H_CPM` on the original graph.
    pub cpm_quality: f64,
    /// Number of outer Leiden iterations executed (`<= MAX_LEIDEN_ITERS`).
    pub iterations: u32,
}
