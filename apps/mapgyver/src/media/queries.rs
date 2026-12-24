//! Immutable app queries share the authored DTO and result with all operation callers.
use super::protocol::*;
use crate::app::{AppEngine, AppNode};
use serde::Deserialize;
use serde_json::Value;

pub(super) fn inspect_channel(
    engine: &AppEngine,
    reference: ChannelReference,
) -> Result<Option<ChannelSnapshot>, String> {
    if !super::visibility::exposed(engine, reference) {
        return Ok(None);
    }
    if engine.node_id_by_uuid(reference.media.0).is_none() || engine.node_id_by_uuid(reference.channel.0).is_none() {
        return Ok(None);
    }
    super::authoring::channel(engine, reference).map(Some)
}

pub(super) fn channel_result(engine: &AppEngine, reference: ChannelReference) -> Result<MediaEditResult, String> {
    let snapshot = inspect_channel(engine, reference)?;
    let source_extent = if let Some(channel) = &snapshot
        && let Some(AppNode::MediaManager(manager)) = engine.nodes.get(super::authoring::manager(engine)?)
    {
        manager.resolutions.source_extent(reference).or_else(|| {
            manager
                .resolutions
                .file_extent(&channel.definition.source, engine.project_directory())
        })
    } else {
        None
    };
    Ok(MediaEditResult::Channel {
        snapshot,
        source_extent,
    })
}

pub(crate) fn query_operation(engine: &AppEngine, operation: &str, payload: &Value) -> Option<Result<Value, String>> {
    match operation {
        "geometryTrack" => return Some(super::extensions::geometry::track_authoring::inspect(engine, payload)),
        "clipLayout" => return Some(super::extensions::clip_layout::inspect(engine, payload)),
        "hasMediaGeneration" | "mediaGenerationInputs" => {
            return Some(super::extensions::edits::generation(
                engine,
                payload,
                operation == "hasMediaGeneration",
            ));
        }
        "extensionInputs" => return Some(super::extensions::edits::inspect(engine, payload)),
        "validateExtensionPatch" => return Some(super::extensions::edits::validate(engine, payload)),
        _ => {}
    }
    #[cfg(particle_gpu)]
    if operation == "inspectSpatialRemoval" {
        return Some(super::extensions::edits::assembly::inspect(engine, payload));
    }
    #[cfg(particle_gpu)]
    if operation == "spatialScene" {
        return Some(super::extensions::spatial_scene(engine, payload));
    }
    #[cfg(native_d3d11)]
    if operation == "spriteScene" {
        return Some(super::extensions::scene::inspect(engine, payload));
    }
    if operation == WEB_RUNTIME_STATUS_OPERATION {
        return Some(serde_json::to_value(super::web::runtime_status()).map_err(|error| error.to_string()));
    }
    if operation == MEDIA_ACTIVITY_OPERATION {
        return Some((|| {
            let Some(AppNode::MediaManager(manager)) = engine.nodes.get(super::authoring::manager(engine)?) else {
                return Err("Medias is missing".into());
            };
            serde_json::to_value(manager.activity.read()).map_err(|error| error.to_string())
        })());
    }
    if operation != MEDIA_OPERATION {
        return None;
    }
    let edit = match MediaEdit::deserialize(payload) {
        Ok(edit) => edit,
        Err(error) => return Some(Err(error.to_string())),
    };
    let edit = match edit {
        MediaEdit::ExecuteCommand { command } => match super::commands::operation(engine, command) {
            Ok(edit) => edit,
            Err(error) => return Some(Err(error)),
        },
        edit => edit,
    };
    let result = match edit {
        MediaEdit::InspectWebcam { reference, refresh } => super::webcam::inspect(engine, reference, refresh),
        MediaEdit::InspectWebControls { reference } => super::web::inspect_controls(engine, reference),
        MediaEdit::InspectShaderUniforms { reference } => super::shader::uniforms::inspect(engine, reference),
        MediaEdit::InspectSequenceBlock { block } => super::sequence::inspect_block(engine, block),
        MediaEdit::InspectSequenceAnimations { block } => super::sequence::animation::inspect(engine, block)
            .map(|targets| MediaEditResult::SequenceAnimations { targets }),
        MediaEdit::InspectSequenceWaveform { block } => Ok(super::sequence::waveforms::inspect(engine, block)),
        MediaEdit::InspectVideoSource { reference } => super::video::authoring::inspect_source(engine, reference)
            .map(|status| MediaEditResult::VideoSource { status }),
        MediaEdit::InspectVideoFrame { reference } => {
            super::video::authoring::inspect_frame(engine, reference).map(|frame| MediaEditResult::VideoFrame { frame })
        }
        MediaEdit::InspectVideo { media } => {
            super::video::authoring::inspect(engine, media).map(|snapshot| MediaEditResult::Video { snapshot })
        }
        MediaEdit::InspectVideoSubtitles { reference } => super::video::authoring::inspect_subtitles(engine, reference),
        MediaEdit::InspectTargetPicker { query } => {
            super::target_picker::read(engine, query).map(|page| MediaEditResult::TargetPicker { page })
        }
        MediaEdit::InspectPictureFile { reference } => {
            super::picture_file::inspect(engine, reference).map(|binding| MediaEditResult::PictureFile { binding })
        }
        MediaEdit::InspectChannel { reference } => channel_result(engine, reference),
        MediaEdit::InspectManager => {
            super::catalog::inspect(engine).map(|snapshot| MediaEditResult::Manager { snapshot })
        }
        MediaEdit::InspectChoices { query } => {
            super::catalog::choices(engine, query).map(|page| MediaEditResult::Choices { page })
        }
        MediaEdit::InspectCommandCatalog => Ok(MediaEditResult::CommandCatalog {
            commands: super::commands::catalog(),
        }),
        MediaEdit::InspectMediaPreview { query } => {
            super::preview_selection::inspect(engine, query).map(|page| MediaEditResult::MediaPreview { page })
        }
        MediaEdit::InspectCompositionEditor { query } => {
            super::composition::query::inspect(engine, query).map(|page| MediaEditResult::CompositionEditor { page })
        }
        MediaEdit::InspectMatrixEditor { query } => {
            crate::matrix::inspect_editor(engine, query).map(|page| MediaEditResult::MatrixEditor { page })
        }
        MediaEdit::InspectMatrixCells { query } => {
            crate::matrix::inspect_cells(engine, query).map(|page| MediaEditResult::MatrixCellLayout { page })
        }
        MediaEdit::InspectSpatialEditor { query } => {
            super::spatial::inspect(engine, query).map(|binding| MediaEditResult::SpatialEditor { binding })
        }
        MediaEdit::InspectParticleCamera { camera } => Ok(MediaEditResult::ParticleCamera {
            preview: super::particle::camera::inspect(engine, camera),
        }),
        MediaEdit::InspectParticlePatterns { scene } => Ok(MediaEditResult::ParticlePatterns {
            preview: super::particle::groups::animation::inspect(engine, scene),
        }),
        MediaEdit::InspectChannels { query } => {
            super::catalog::channels(engine, query).map(|page| MediaEditResult::Channels { page })
        }
        _ => return None,
    };
    Some(result.and_then(|result| serde_json::to_value(result).map_err(|error| error.to_string())))
}
