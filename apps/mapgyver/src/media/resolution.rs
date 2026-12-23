//! Backend source validation and size policy; observations are separate from project data.
mod files;
mod observations;
pub(crate) use observations::{ResolutionSnapshot, RuntimeResolutions};
#[cfg(test)]
mod tests;

use golden_video::{Extent2D, LinearColor, TextureDescriptor};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::protocol::{ChannelDefinition, ChannelSource, MediaKind, SizePolicy};

pub const MAX_CHANNEL_DIMENSION: u32 = 16_384;

pub fn default_canvas() -> Extent2D {
    Extent2D::new(1920, 1080).expect("nonempty backend canvas")
}

/// Authored sizing first; automatic IO sources use fenced preparation metadata, never engine IO.
pub(crate) fn channel_extent(
    engine: &crate::app::AppEngine,
    reference: super::protocol::ChannelReference,
) -> Result<Extent2D, String> {
    resolve_channel_extent(engine, reference, false)
}

pub(crate) fn channel_extent_with_file_metadata(
    engine: &crate::app::AppEngine,
    reference: super::protocol::ChannelReference,
) -> Result<Extent2D, String> {
    resolve_channel_extent(engine, reference, true)
}

fn resolve_channel_extent(
    engine: &crate::app::AppEngine,
    mut reference: super::protocol::ChannelReference,
    probe_files: bool,
) -> Result<Extent2D, String> {
    let mut seen = std::collections::HashSet::new();
    // Validate virtual channel membership once; do not resolve the full Reference chain per hop.
    let mut definition = super::channel(engine, reference)?.definition;
    loop {
        if seen.len() == 4096 || !seen.insert(reference) {
            return Err("source resolution dependency limit or cycle".into());
        }
        if let Some(parent) = engine
            .node_id_by_uuid(reference.media.0)
            .and_then(|id| engine.nodes.get(id))
            .and_then(|media| super::fx::parent_output(engine, media))
        {
            reference = parent;
            definition = super::channel(engine, reference)?.definition;
            continue;
        }
        if let SizePolicy::Fixed { extent } = definition.size {
            return Ok(extent);
        }
        if let ChannelSource::Reference { target: Some(target) } = definition.source {
            reference = target;
            definition = super::channel(engine, reference)?.definition;
            continue;
        }
        if let Some(extent) = resolve(&definition, SourceObservation::Unavailable)?.extent {
            return Ok(extent);
        }
        let manager = super::authoring::manager(engine)?;
        let Some(crate::app::AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
            unreachable!()
        };
        return manager
            .resolutions
            .extent(reference)
            .or_else(|| {
                if probe_files {
                    manager
                        .resolutions
                        .file_extent(&definition.source, engine.project_directory())
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                "source dimensions are unavailable; wait for source preparation or configure its Resolution".into()
            });
    }
}

impl Default for ChannelDefinition {
    fn default() -> Self {
        Self::for_media(MediaKind::SolidColor)
    }
}

impl ChannelDefinition {
    pub fn for_media(kind: MediaKind) -> Self {
        let source = match kind {
            MediaKind::ParticleSystem => ChannelSource::ParticleSystem,
            MediaKind::Extension => ChannelSource::Extension,
            MediaKind::Sequence => ChannelSource::Sequence {
                canvas: default_canvas(),
            },
            MediaKind::Reference => ChannelSource::Reference { target: None },
            MediaKind::Picture => ChannelSource::Picture { file: None },
            MediaKind::Video => ChannelSource::Video { file: None },
            MediaKind::Webcam => ChannelSource::Webcam {
                settings: Default::default(),
            },
            MediaKind::KinectV2 => ChannelSource::KinectV2 {
                settings: Default::default(),
            },
            MediaKind::Web => ChannelSource::Web {
                input: super::protocol::WebSource::Url { url: String::new() },
                texture: None,
            },
            MediaKind::Shader => ChannelSource::Shader {
                format: golden_video::shader::FragmentFormat::Glsl,
                textures: Default::default(),
                input: super::protocol::ShaderInput::Embedded {
                    code: super::shader::DEFAULT_CODE.into(),
                },
            },
            MediaKind::Composition => ChannelSource::Composition {
                canvas: default_canvas(),
            },
            MediaKind::Matrix => ChannelSource::Matrix {
                output: crate::matrix::protocol::MatrixOutput::Final {
                    definition: crate::matrix::protocol::MatrixDefinition::default(),
                },
            },
            MediaKind::SolidColor => ChannelSource::SolidColor { rgba: [1.0; 4] },
            MediaKind::Text => ChannelSource::Text {
                text: super::text::DEFAULT_CONTENT.into(),
                size: super::text::DEFAULT_SIZE,
                rgba: [1.0; 4],
            },
            MediaKind::SharedTexture => ChannelSource::Spout { sender: None },
            MediaKind::Ndi => ChannelSource::Ndi { sender: None },
            MediaKind::Omt => ChannelSource::Omt { sender: None },
        };
        Self {
            source,
            size: SizePolicy::Automatic,
            fit_mode: super::protocol::MediaFitMode::Fit,
        }
    }

    pub fn media_kind(&self) -> MediaKind {
        match self.source {
            ChannelSource::ParticleSystem => MediaKind::ParticleSystem,
            ChannelSource::Extension => MediaKind::Extension,
            ChannelSource::Sequence { .. } => MediaKind::Sequence,
            ChannelSource::Reference { .. } => MediaKind::Reference,
            ChannelSource::Picture { .. } => MediaKind::Picture,
            ChannelSource::Video { .. } => MediaKind::Video,
            ChannelSource::Webcam { .. } => MediaKind::Webcam,
            ChannelSource::KinectV2 { .. } => MediaKind::KinectV2,
            ChannelSource::Web { .. } => MediaKind::Web,
            ChannelSource::Shader { .. } => MediaKind::Shader,
            ChannelSource::Composition { .. } => MediaKind::Composition,
            ChannelSource::Matrix { .. } => MediaKind::Matrix,
            ChannelSource::SolidColor { .. } => MediaKind::SolidColor,
            ChannelSource::Text { .. } => MediaKind::Text,
            ChannelSource::Spout { .. } => MediaKind::SharedTexture,
            ChannelSource::Ndi { .. } => MediaKind::Ndi,
            ChannelSource::Omt { .. } => MediaKind::Omt,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if let SizePolicy::Fixed { extent } = self.size {
            validate_extent(extent)?;
        }
        match &self.source {
            ChannelSource::ParticleSystem | ChannelSource::Extension => {}
            ChannelSource::Reference { .. } => {}
            ChannelSource::Matrix { output } => {
                if let crate::matrix::protocol::MatrixOutput::Final { definition } = output {
                    definition.validate()?;
                }
            }
            ChannelSource::Picture { .. } | ChannelSource::Video { .. } => {}
            ChannelSource::Webcam { settings } => settings.validate()?,
            ChannelSource::KinectV2 { settings } => settings.validate()?,
            ChannelSource::Web { input, .. } => input.validate()?,
            ChannelSource::Shader {
                input: super::protocol::ShaderInput::Embedded { code },
                ..
            } => super::shader::validate_code(code)?,
            ChannelSource::Shader {
                input: super::protocol::ShaderInput::File { .. },
                ..
            } => {}
            ChannelSource::Composition { canvas } | ChannelSource::Sequence { canvas } => validate_extent(*canvas)?,
            ChannelSource::SolidColor { rgba } => {
                LinearColor::from_straight(rgba[0], rgba[1], rgba[2], rgba[3]).map_err(|e| e.to_string())?;
            }
            ChannelSource::Text { text, size, rgba } => {
                super::text::validate(text, *size, *rgba)?;
            }
            ChannelSource::Spout { sender } => {
                if sender
                    .as_ref()
                    .is_some_and(|s| s.is_empty() || s.len() > 255 || s.contains('\0'))
                {
                    return Err("Spout selector must contain 1..255 UTF-8 bytes without NUL".into());
                }
            }
            ChannelSource::Omt { sender } => {
                if sender.as_ref().is_some_and(|name| !crate::omt::valid_address(name)) {
                    return Err("OMT selector must be a nonempty source name or omt:// address (at most 1023 UTF-8 bytes, without NUL)".into());
                }
            }
            ChannelSource::Ndi { sender } => {
                if sender
                    .as_ref()
                    .is_some_and(|name| name.is_empty() || name.contains('\0'))
                {
                    return Err("NDI selector must contain an exact nonempty source name without NUL".into());
                }
            }
        }
        Ok(())
    }
}

fn validate_extent(extent: Extent2D) -> Result<(), String> {
    if extent.width() > MAX_CHANNEL_DIMENSION || extent.height() > MAX_CHANNEL_DIMENSION {
        return Err("channel extent exceeds the 16384-texel authoring limit".into());
    }
    Ok(())
}

/// Runtime metadata supplied for the exact selected source; never serialized into a project.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceObservation {
    Unavailable,
    Available(TextureDescriptor),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ChannelAvailability {
    Missing,
    Disabled,
    Ready,
    Unconfigured,
    Unavailable,
    Incompatible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChannelResolution {
    pub extent: Option<Extent2D>,
    pub availability: ChannelAvailability,
    /// Dimensions observed on the external source before fitting it into the channel canvas.
    pub source_extent: Option<Extent2D>,
}

pub fn resolve(definition: &ChannelDefinition, observed: SourceObservation) -> Result<ChannelResolution, String> {
    definition.validate()?;
    let (intrinsic, availability) = match &definition.source {
        ChannelSource::Reference { target } => match observed {
            SourceObservation::Available(actual) => (Some(actual.extent), ChannelAvailability::Ready),
            SourceObservation::Unavailable => (
                None,
                if target.is_some() {
                    ChannelAvailability::Missing
                } else {
                    ChannelAvailability::Unconfigured
                },
            ),
        },
        ChannelSource::Matrix { output } => match observed {
            SourceObservation::Available(actual) => (Some(actual.extent), ChannelAvailability::Ready),
            SourceObservation::Unavailable => (
                match output {
                    crate::matrix::protocol::MatrixOutput::Final { definition } => Some(definition.canvas),
                    _ => None,
                },
                ChannelAvailability::Unavailable,
            ),
        },
        ChannelSource::Composition { canvas } | ChannelSource::Sequence { canvas } => (
            Some(*canvas),
            match observed {
                SourceObservation::Available(actual)
                    if actual.extent
                        == match definition.size {
                            SizePolicy::Automatic => *canvas,
                            SizePolicy::Fixed { extent } => extent,
                        } =>
                {
                    ChannelAvailability::Ready
                }
                SourceObservation::Available(_) => ChannelAvailability::Incompatible,
                SourceObservation::Unavailable => ChannelAvailability::Unavailable,
            },
        ),
        ChannelSource::SolidColor { .. } | ChannelSource::Text { .. } => {
            (Some(default_canvas()), ChannelAvailability::Ready)
        }
        ChannelSource::Extension => match observed {
            SourceObservation::Available(actual) => (Some(actual.extent), ChannelAvailability::Ready),
            SourceObservation::Unavailable => (Some(default_canvas()), ChannelAvailability::Unavailable),
        },
        ChannelSource::ParticleSystem => (
            Some(default_canvas()),
            match observed {
                SourceObservation::Available(_) => ChannelAvailability::Ready,
                SourceObservation::Unavailable => ChannelAvailability::Unavailable,
            },
        ),
        ChannelSource::Webcam { settings } => match observed {
            _ if settings.device.is_none() => (None, ChannelAvailability::Unconfigured),
            SourceObservation::Available(actual) => (Some(actual.extent), ChannelAvailability::Ready),
            SourceObservation::Unavailable => (
                settings
                    .mode
                    .as_ref()
                    .and_then(|mode| Extent2D::new(mode.width, mode.height).ok()),
                ChannelAvailability::Unavailable,
            ),
        },
        ChannelSource::KinectV2 { settings } => (
            Some(settings.mode.extent()),
            match observed {
                SourceObservation::Available(actual) if actual.extent == settings.mode.extent() => {
                    ChannelAvailability::Ready
                }
                SourceObservation::Available(_) => ChannelAvailability::Incompatible,
                SourceObservation::Unavailable => ChannelAvailability::Unavailable,
            },
        ),
        ChannelSource::Web { input, .. } => (
            Some(default_canvas()),
            match observed {
                _ if !input.configured() => ChannelAvailability::Unconfigured,
                SourceObservation::Available(actual)
                    if actual.extent
                        == match definition.size {
                            SizePolicy::Automatic => default_canvas(),
                            SizePolicy::Fixed { extent } => extent,
                        } =>
                {
                    ChannelAvailability::Ready
                }
                SourceObservation::Available(_) => ChannelAvailability::Incompatible,
                SourceObservation::Unavailable => ChannelAvailability::Unavailable,
            },
        ),
        ChannelSource::Shader { input, .. } => (
            Some(default_canvas()),
            match input {
                super::protocol::ShaderInput::Embedded { code } if code.trim().is_empty() => {
                    ChannelAvailability::Unconfigured
                }
                super::protocol::ShaderInput::File { file: None } => ChannelAvailability::Unconfigured,
                _ => ChannelAvailability::Unavailable,
            },
        ),
        ChannelSource::Picture { file: None } | ChannelSource::Video { file: None } => {
            (None, ChannelAvailability::Unconfigured)
        }
        ChannelSource::Picture { file: Some(_) } | ChannelSource::Video { file: Some(_) } => match observed {
            SourceObservation::Unavailable => (None, ChannelAvailability::Unavailable),
            SourceObservation::Available(actual) => (Some(actual.extent), ChannelAvailability::Ready),
        },
        ChannelSource::Spout { sender: None }
        | ChannelSource::Ndi { sender: None }
        | ChannelSource::Omt { sender: None } => (None, ChannelAvailability::Unconfigured),
        ChannelSource::Spout { .. } | ChannelSource::Ndi { .. } | ChannelSource::Omt { .. } => match observed {
            SourceObservation::Unavailable => (None, ChannelAvailability::Unavailable),
            SourceObservation::Available(actual)
                if actual.extent.width() <= MAX_CHANNEL_DIMENSION
                    && actual.extent.height() <= MAX_CHANNEL_DIMENSION =>
            {
                (Some(actual.extent), ChannelAvailability::Ready)
            }
            SourceObservation::Available(_) => (None, ChannelAvailability::Incompatible),
        },
    };
    let source_extent = match (&definition.source, observed) {
        (
            ChannelSource::Picture { file: Some(_) }
            | ChannelSource::Video { file: Some(_) }
            | ChannelSource::Webcam { .. }
            | ChannelSource::KinectV2 { .. }
            | ChannelSource::Spout { sender: Some(_) }
            | ChannelSource::Ndi { sender: Some(_) }
            | ChannelSource::Omt { sender: Some(_) },
            SourceObservation::Available(actual),
        ) if availability == ChannelAvailability::Ready => Some(actual.extent),
        _ => None,
    };
    Ok(ChannelResolution {
        extent: match definition.size {
            SizePolicy::Automatic => intrinsic,
            SizePolicy::Fixed { extent } => Some(extent),
        },
        availability,
        source_extent,
    })
}
