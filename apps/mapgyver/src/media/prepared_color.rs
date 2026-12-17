use golden_core::extensions::{
    Cardinality, ContractDescriptor, ContractKey, ContractResult, Diagnostic, DiagnosticCode, DiagnosticPhase,
    ExecutionClass, ExtensionBuilder, FallbackPolicy, FeatureBudget, NativeSchema, Participation, PreparationPolicy,
    QualifiedId, RetirementPolicy, Schema, SchemaDocument, SelectionScope,
};

pub(crate) const CHOICE: &str = "prepared_color_provider";

pub(crate) fn key() -> &'static ContractKey {
    static KEY: std::sync::OnceLock<ContractKey> = std::sync::OnceLock::new();
    KEY.get_or_init(|| "mapgyver.media.prepared-color@1".parse().unwrap())
}

pub(super) fn schema() -> NativeSchema<[f32; 4]> {
    NativeSchema::checked(
        SchemaDocument {
            root: Schema::List {
                min_items: 4,
                max_items: 4,
                item: Box::new(Schema::Number {
                    min: Some(0.0),
                    max: Some(1.0),
                }),
            },
            definitions: Vec::new(),
        },
        |rgba: &[f32; 4]| {
            golden_video::LinearColor::from_straight(rgba[0], rgba[1], rgba[2], rgba[3])
                .map(|_| ())
                .map_err(|error| {
                    Box::new(Diagnostic::new(
                        DiagnosticPhase::Invoke,
                        DiagnosticCode::InvalidPayload,
                        error.to_string(),
                    ))
                })
        },
    )
}

pub(crate) fn register(builder: &mut ExtensionBuilder<'_>) -> ContractResult<()> {
    let identity: QualifiedId = "mapgyver:identity-color".parse().unwrap();
    let input = schema();
    let output = schema();
    let decision = builder.decision(
        ContractDescriptor {
            owner: "mapgyver".parse().unwrap(),
            key: key().clone(),
            minor: 0,
            documentation: "Transform a generator's straight linear RGBA before compositing. Each component is between zero and one.".into(),
            input: input.document().clone(),
            output: output.document().clone(),
            contribution: None,
            cardinality: Cardinality::Single,
            participation: [Participation::Replace].into(),
            selection: SelectionScope::Project,
            classes: [ExecutionClass::Rust, ExecutionClass::QuickJs].into(),
            budget: FeatureBudget {
                max_input_bytes: 256,
                max_output_bytes: 256,
                timeout_ms: 50,
            },
            permissions: Vec::new(),
            default_implementation: Some(identity.clone()),
            fallback: FallbackPolicy::UseBuiltIn,
            preparation: PreparationPolicy::Prepare,
            retirement: RetirementPolicy::Cancel,
        },
        input,
        output,
    )?;
    builder.builtin(&decision, identity, Ok)?;
    builder.bind_project_choice(&decision, &[crate::app::render_quality::DECL, CHOICE])
}
