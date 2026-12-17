//! MapGyver's channel and viewport adapters for package-declared Golden Video inputs.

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
use golden_video::{
    Extent2D, TextureDescriptor, TextureId,
    compute::ComputeInvocation,
    extension::{PreparedVideoProgram, VideoProgram},
};
use std::sync::OnceLock;

use super::{
    AuthoredDefinition, ContractKey, ContractResult, DiagnosticPhase, ExtensionViewportAction, FieldInput, LocalId,
    Node, NodeId, QualifiedId, invalid,
};
use golden_core::extensions::AuthoredField;

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "golden.video.compute@1".parse().unwrap())
}

fn implementation(renderer: QualifiedId) -> ImplementationKey {
    ImplementationKey {
        contract: key().clone(),
        implementation: renderer,
    }
}

pub(super) fn validate(
    program: VideoProgram,
    fields: &[AuthoredField],
    actions: &[ExtensionViewportAction],
) -> ContractResult<()> {
    let reject = |message| invalid(DiagnosticPhase::Prepare, message);
    if program.resolution.is_none() {
        return Err(reject("A GPU media source must declare host-sized resolution"));
    }
    let bindings = program
        .bindings
        .ok_or_else(|| reject("A GPU media source must declare its input bindings"))?;
    let default = |path: &str| {
        let mut fields = fields;
        let mut segments = path.split('/').peekable();
        while let Some(segment) = segments.next() {
            let field = fields
                .iter()
                .find(|field| field.required && field.id.as_str() == segment)?;
            match &field.definition {
                AuthoredDefinition::Parameter { default, .. } if segments.peek().is_none() => {
                    return Some(default.clone());
                }
                AuthoredDefinition::Folder { fields: children, .. } => fields = children,
                _ => return None,
            }
        }
        None
    };
    bindings
        .pack_uniforms(default)
        .map_err(|error| invalid(DiagnosticPhase::Prepare, &error))?;
    if program.texture_input.is_some() != bindings.texture.is_some() {
        return Err(reject(
            "A GPU media source must bind its input texture to an authored Reference",
        ));
    }
    if let Some(texture) = &bindings.texture
        && !matches!(default(texture), Some(ParamValue::Reference(_)))
    {
        return Err(reject(
            "A GPU media source texture must name a required Reference setting",
        ));
    }
    if let Some(pointer) = &bindings.pointer
        && !actions
            .iter()
            .any(|action| matches!(action, ExtensionViewportAction::Pointer { id } if *id == pointer.tool))
    {
        return Err(reject(
            "A GPU media source pointer must name a Pointer action on its editor",
        ));
    }
    Ok(())
}

fn active_program(
    engine: &AppEngine,
    renderer: QualifiedId,
) -> Result<PreparedContribution<PreparedVideoProgram>, String> {
    engine
        .extension_registry()
        .ok_or("The extension registry is unavailable")?
        .prepared_contribution(&implementation(renderer))
        .map_err(|error| error.message.clone())
}

pub(super) fn accepts_pointer(engine: &AppEngine, renderer: QualifiedId, tool: &LocalId) -> bool {
    active_program(engine, renderer).ok().is_some_and(|program| {
        program
            .value()
            .ok()
            .and_then(PreparedVideoProgram::bindings)
            .and_then(|bindings| bindings.pointer.as_ref())
            .is_some_and(|pointer| pointer.tool == *tool)
    })
}

type Uniforms = Vec<(usize, Vec<u8>)>;

#[derive(Clone, PartialEq)]
pub(in crate::media) struct Source {
    renderer: QualifiedId,
    uniforms: Uniforms,
    pointer: Option<FieldInput>,
    pub(in crate::media) input: Option<ChannelReference>,
}

pub(super) fn capture(
    engine: &AppEngine,
    root: NodeId,
    renderer: QualifiedId,
    samples: &Samples,
    guards: &mut Vec<RevisionGuard>,
    pointer: FieldInput,
) -> Result<Source, String> {
    let program = active_program(engine, renderer.clone())?;
    let bindings = program
        .value()
        .map_err(|error| error.message.clone())?
        .bindings()
        .ok_or("The GPU media source has no declared bindings")?;
    let value = |path: &str| {
        let field = path.split('/').try_fold(engine.nodes.get(root)?, |parent, segment| {
            source_parameters::children(engine, parent.id())
                .find(|child| child.node_data().meta.decl_id.0.as_str() == segment)
        })?;
        samples
            .get(&field.id())
            .cloned()
            .or_else(|| field.engine_param_snapshot().map(|value| value.value))
    };
    let uniforms = bindings.pack_uniforms(value)?;
    let input = match &bindings.texture {
        Some(field) => {
            let Some(ParamValue::Reference(texture)) = value(field) else {
                return Err(format!("Video parameter {field} requires a Reference"));
            };
            source_selection(engine, texture.uuid)
                .ok()
                .map(|selection| selection.capture(engine, guards))
                .transpose()?
                .flatten()
        }
        None => None,
    };
    Ok(Source {
        renderer,
        uniforms,
        pointer: bindings.pointer.as_ref().map(|_| pointer),
        input,
    })
}

pub(in crate::media) struct Prepared {
    program: PreparedContribution<PreparedVideoProgram>,
    uniforms: Uniforms,
    pointer: Option<FieldInput>,
    pub(in crate::media) input: Option<ChannelReference>,
}

impl Source {
    pub(in crate::media) fn prepare(&self, runtime: &ProductionRuntime<AppNode>) -> ContractResult<Prepared> {
        let program = runtime
            .extension_registry()
            .prepared_contribution(&implementation(self.renderer.clone()))?;
        Ok(Prepared {
            program,
            uniforms: self.uniforms.clone(),
            pointer: self.pointer.clone(),
            input: self.input,
        })
    }
}

impl Prepared {
    pub(in crate::media) fn texture_input_descriptor(&self) -> Option<TextureDescriptor> {
        self.program.value().ok()?.texture_input_descriptor()
    }

    pub(in crate::media) fn texture_input_at_extent(&self, extent: Extent2D) -> Option<TextureDescriptor> {
        self.program.value().ok()?.texture_input_descriptor_at_extent(extent)
    }

    pub(in crate::media) fn bind(
        &self,
        extent: Extent2D,
        texture: Option<TextureId>,
    ) -> Result<ComputeInvocation, String> {
        let lease = self.program.lease();
        let program = self.program.value().map_err(|error| error.message.clone())?;
        let uniforms: Vec<_> = self
            .uniforms
            .iter()
            .map(|(slot, bytes)| (*slot, bytes.as_slice()))
            .collect();
        let mut invocation = program
            .bind_at_extent(lease.identity(), lease.guard(), extent, texture, &uniforms)
            .map_err(|error| error.to_string())?;
        if let Some(input) = &self.pointer
            && let Some(pointer) = program.bindings().and_then(|bindings| bindings.pointer.as_ref())
        {
            invocation
                .set_live_uniform(pointer.resource, input.uniform())
                .map_err(|error| error.to_string())?;
        }
        Ok(invocation)
    }
}
