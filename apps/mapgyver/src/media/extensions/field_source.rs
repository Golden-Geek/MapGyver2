//! MapGyver settings and the per-source binding for a prepared Golden Video field.

use crate::{
    app::{AppEngine, AppNode},
    media::{protocol::ChannelReference, sequence::animation::Samples, source_parameters, source_selection},
};
use golden_core::{
    application::ProductionRuntime,
    extensions::{ImplementationKey, PreparedContribution},
    parameter::ParamValue,
};
use golden_io::RevisionGuard;
use golden_video::{TextureDescriptor, TextureId, compute::ComputeInvocation, extension::PreparedVideoProgram};
use std::sync::OnceLock;

use super::{
    AuthoredDefinition, ContractKey, ContractResult, DiagnosticPhase, ExtensionViewportAction, FieldInput, Node,
    NodeId, QualifiedId, invalid,
};
use golden_core::extensions::AuthoredField;

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "golden.video.compute@1".parse().unwrap())
}

fn settings(values: impl Fn(&str) -> Option<ParamValue>) -> Option<([f32; 8], golden_core::node::NodeUuid)> {
    let ParamValue::Float(gain) = values("gain")? else {
        return None;
    };
    let ParamValue::Float(decay) = values("decay")? else {
        return None;
    };
    let ParamValue::Color(r, g, b, a) = values("tint")? else {
        return None;
    };
    let ParamValue::Reference(texture) = values("texture")? else {
        return None;
    };
    let components = [gain, decay, 0.0, 0.0, r, g, b, a];
    if components.iter().any(|value| !(0.0..=1.0).contains(value)) {
        return None;
    }
    Some((components.map(|value| value as f32), texture.uuid))
}

pub(super) fn validate_fields(fields: &[AuthoredField]) -> ContractResult<()> {
    if fields.len() == 4
        && settings(|name| {
            fields.iter().find_map(|field| match &field.definition {
                AuthoredDefinition::Parameter { default, .. } if field.required && field.id.as_str() == name => {
                    Some(default.clone())
                }
                _ => None,
            })
        })
        .is_some()
    {
        Ok(())
    } else {
        Err(invalid(
            DiagnosticPhase::Prepare,
            "GPU fields require typed Gain, Decay, Tint and Texture settings",
        ))
    }
}

pub(super) fn validate_view_actions(actions: &[ExtensionViewportAction]) -> ContractResult<()> {
    if matches!(actions, [ExtensionViewportAction::Pointer { id }] if id.as_str() == "attract") {
        Ok(())
    } else {
        Err(invalid(
            DiagnosticPhase::Prepare,
            "GPU field editors require the attract pointer tool",
        ))
    }
}

#[derive(Clone, PartialEq)]
pub(in crate::media) struct Source {
    renderer: QualifiedId,
    uniform: [f32; 8],
    pointer: Option<FieldInput>,
    pub(in crate::media) input: Option<ChannelReference>,
}

pub(super) fn capture(
    engine: &AppEngine,
    root: NodeId,
    renderer: QualifiedId,
    samples: &Samples,
    guards: &mut Vec<RevisionGuard>,
    pointer: Option<FieldInput>,
) -> Result<Option<Source>, String> {
    let Some((uniform, input)) = settings(|name| {
        let field = source_parameters::children(engine, root)
            .find(|child| child.node_data().meta.decl_id.0.as_str() == name)?;
        samples
            .get(&field.id())
            .cloned()
            .or_else(|| field.engine_param_snapshot().map(|value| value.value))
    }) else {
        return Ok(None);
    };
    let input = source_selection(engine, input)
        .ok()
        .map(|selection| selection.capture(engine, guards))
        .transpose()?
        .flatten();
    Ok(Some(Source {
        renderer,
        uniform,
        pointer,
        input,
    }))
}

pub(in crate::media) struct Prepared {
    program: PreparedContribution<PreparedVideoProgram>,
    uniform: [u8; 32],
    pointer: Option<FieldInput>,
    pub(in crate::media) input: Option<ChannelReference>,
}

impl Source {
    pub(in crate::media) fn prepare(&self, runtime: &ProductionRuntime<AppNode>) -> ContractResult<Prepared> {
        let program = runtime.extension_registry().prepared_contribution(&ImplementationKey {
            contract: key().clone(),
            implementation: self.renderer.clone(),
        })?;
        let mut uniform = [0; 32];
        for (bytes, value) in uniform.chunks_exact_mut(4).zip(self.uniform) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        Ok(Prepared {
            program,
            uniform,
            pointer: self.pointer.clone(),
            input: self.input,
        })
    }
}

impl Prepared {
    pub(in crate::media) fn texture_input_descriptor(&self) -> Option<TextureDescriptor> {
        self.program.value().ok()?.texture_input_descriptor()
    }

    pub(in crate::media) fn bind(&self, texture: Option<TextureId>) -> Option<ComputeInvocation> {
        let lease = self.program.lease();
        let mut invocation = self
            .program
            .value()
            .ok()?
            .bind(lease.identity(), lease.guard(), texture, &[(0, &self.uniform)])
            .ok()?;
        if let Some(pointer) = &self.pointer {
            invocation.set_live_uniform(5, pointer.uniform()).ok()?;
        }
        Some(invocation)
    }
}
