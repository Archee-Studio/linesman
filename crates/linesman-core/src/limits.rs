use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_package_bytes: u64,
    pub max_sheets: usize,
    pub max_entities_per_sheet: usize,
    pub max_flat_prims_per_sheet: usize,
    pub max_insert_depth: usize,
    pub max_hatch_segments: usize,
    pub max_bbox_extent: f64,
    pub max_step_entities: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 20 * 1024 * 1024,
            max_package_bytes: 400 * 1024 * 1024,
            max_sheets: 1_000,
            max_entities_per_sheet: 200_000,
            max_flat_prims_per_sheet: 1_000_000,
            max_insert_depth: 16,
            max_hatch_segments: 150_000,
            max_bbox_extent: 1.0e9,
            max_step_entities: 5_000_000,
        }
    }
}
