//! The reader of this machine: it finds the allowed folders in the file system and reads the
//! images from it.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use super::encode::encode_prompt_images;
use super::paths::resolve_allowed_dirs;
use super::places::{Places, ProcessPlaces};
use super::prepare::prepare_prompt_images;
use super::read::RealDisk;
use super::scan::has_image_candidates;
use super::{ImageFailure, LocalImages, PreparedPrompt};
use crate::config::dirs::normalize_image_dirs;

/// Reads the local images of a prompt from the disk of this process.
#[derive(Clone)]
pub struct DiskImages {
    places: Arc<dyn Places + Send + Sync>,
}

impl DiskImages {
    pub fn new() -> Self {
        Self::with_places(Arc::new(ProcessPlaces))
    }

    /// A reader that takes the working directory, the home and the temporary folders from
    /// `places`. Tests use this to keep the environment of the process out of the way.
    pub fn with_places(places: Arc<dyn Places + Send + Sync>) -> Self {
        Self { places }
    }
}

impl Default for DiskImages {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalImages for DiskImages {
    fn has_candidates(&self, message: &str) -> bool {
        has_image_candidates(message)
    }

    fn has_directories(&self, setting: &Value) -> bool {
        !normalize_image_dirs(setting).is_empty()
    }

    fn prepare(
        &self,
        setting: &Value,
        client_roots: &[PathBuf],
        message: &str,
        task_id: &str,
    ) -> Result<PreparedPrompt, ImageFailure> {
        let roots = resolve_allowed_dirs(setting, client_roots, self.places.as_ref())
            .map_err(|error| ImageFailure(error.to_string()))?;
        let home = self.places.home();
        let prepared = prepare_prompt_images(message, task_id, &roots, home.as_deref(), &RealDisk);
        Ok(PreparedPrompt {
            prompt: prepared.prompt,
            images: encode_prompt_images(&prepared.images),
            skipped: prepared.skipped,
        })
    }
}
