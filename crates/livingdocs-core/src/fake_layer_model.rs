//! A layer model for the test mode, without network: it marks by the folders, as the composer
//! packages a project without marks.

use std::path::Path;

use crate::auto_sync::folder_layer;
use crate::claude_code::ClaudeCodeError;
use crate::layer_marking::{LayerModel, LayerRule, original_path};
use crate::mirror::files_under;

#[derive(Debug, Default, Clone, Copy)]
pub struct FakeLayerModel;

impl LayerModel for FakeLayerModel {
    fn rules(&self, mirror: &Path, _request: &str) -> Result<Vec<LayerRule>, ClaudeCodeError> {
        Ok(files_under(mirror)
            .into_iter()
            .map(|file| {
                let path = original_path(&file).to_string();
                LayerRule {
                    layer: folder_layer(&path),
                    path,
                }
            })
            .collect())
    }
}
