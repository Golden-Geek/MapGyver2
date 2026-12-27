//! Contribution and proposal shapes for Golden's schema compiler.
use super::*;
use golden_core::extensions::TaggedVariant;

pub const MAX_REPAIR_DIAGNOSTICS: u32 = 64;
pub(in crate::media::extensions) const MAX_TIMELINE_CLIPS: u32 = 192;
pub(in crate::media::extensions) const MAX_PROPOSAL_TOOLS: u32 = 64;
pub(in crate::media::extensions) const MAX_POSE_SELECTION: usize = 64;
pub(in crate::media::extensions) const MAX_POSE_BOUNDS: usize = 256;
pub(in crate::media::extensions) const MAX_GENERATION_SAMPLES: u32 = 256;

fn optional(name: &str, schema: Schema) -> Field {
    Field {
        required: false,
        ..field(name, schema)
    }
}

fn list(min_items: u32, max_items: u32, item: Schema) -> Schema {
    Schema::List {
        min_items,
        max_items,
        item: Box::new(item),
    }
}

fn record(fields: Vec<Field>) -> Schema {
    Schema::Record { fields }
}
fn id() -> Schema {
    string(64)
}
fn path() -> Schema {
    list(1, 16, id())
}

fn union(choices: Vec<(&str, Vec<Field>)>) -> Schema {
    Schema::TaggedUnion {
        tag: "kind".into(),
        variants: choices
            .into_iter()
            .map(|(name, fields)| TaggedVariant {
                id: name.parse().unwrap(),
                fields,
            })
            .collect(),
    }
}

fn pose_sampling() -> Schema {
    record(vec![
        field("count", Schema::Integer { min: 1, max: 33 }),
        field("spanSeconds", Schema::Integer { min: 0, max: 10 }),
    ])
}

pub(in crate::media::extensions) fn proposals(reviewed_service: bool) -> Field {
    let mut tool = vec![
        field("view", id()),
        field("id", id()),
        field("label", string(96)),
        optional("poseSamples", pose_sampling()),
        optional("trackInputs", list(0, 8, path())),
    ];
    if reviewed_service {
        tool.push(optional(
            "reviewedService",
            record(vec![
                field("key", string(192)),
                field("action", id()),
                optional("menu", id()),
                optional(
                    "inspection",
                    record(vec![field("method", id()), optional("poseSamples", pose_sampling())]),
                ),
            ]),
        ));
    }
    optional(
        "proposals",
        record(vec![
            field("roots", list(1, 4, keys(ROOTS))),
            field("operations", list(1, OPERATIONS.len() as u32, keys(OPERATIONS))),
            optional("reviewMetadata", Schema::Boolean),
            optional("timelineAppend", Schema::Boolean),
            optional("tools", list(1, MAX_PROPOSAL_TOOLS, record(tool))),
        ]),
    )
}

pub(in crate::media::extensions) fn generation() -> Field {
    let aliases = || list(0, 64, record(vec![field("alias", id()), field("path", path())]));
    optional(
        "generation",
        record(vec![
            field("service", string(192)),
            field("settings", aliases()),
            field("cueFields", aliases()),
            optional("frameSize", Schema::Boolean),
            optional("cueTitles", Schema::Boolean),
            optional("referenceImages", Schema::Boolean),
            optional("frameGuides", Schema::Boolean),
            optional("repairs", Schema::Boolean),
            optional("outlines", Schema::Boolean),
            optional("inspection", Schema::Boolean),
        ]),
    )
}

pub fn contribution() -> SchemaDocument {
    let mut fields = super::super::source_fields();
    fields.extend([optional("geometry", geometry()), proposals(true), generation()]);
    document(record(fields))
}

pub(in crate::media::extensions) fn geometry() -> Schema {
    let view = record(vec![
        field("id", id()),
        field("label", string(96)),
        field("enabled", Schema::Boolean),
        optional("resolveWhen", path()),
        optional("resolveFallback", Schema::Boolean),
    ]);
    let spatial = record(vec![
        optional("parent", path()),
        optional("nodeHierarchy", Schema::Boolean),
        optional("pivot", path()),
        field("position", path()),
        field("rotation", path()),
        field("scale", path()),
        field("boundsCenter", path()),
        field("boundsSize", path()),
        field("drawable", path()),
    ]);
    let surface_field = || {
        record(vec![
            field("path", path()),
            optional(
                "through",
                record(vec![field("link", path()), field("collection", path())]),
            ),
        ])
    };
    let surface = record(vec![
        field("collection", path()),
        field("owner", path()),
        field("visible", path()),
        field("boundsCenter", surface_field()),
        field("boundsSize", surface_field()),
    ]);
    let camera = record(vec![
        field("eye", path()),
        field("target", path()),
        optional("eyeParent", path()),
        optional("targetParent", path()),
        optional("targetBounds", path()),
        optional("fov", path()),
        optional("roll", path()),
        optional("focus", path()),
    ]);
    let column = union(vec![
        ("field", vec![field("path", path())]),
        (
            "surface-field",
            vec![field("field", surface_field()), optional("fallback", path())],
        ),
        (
            "surface-choice",
            vec![field("field", surface_field()), field("keys", list(1, 128, id()))],
        ),
        ("bounds-center", vec![]),
        ("bounds-size", vec![]),
        ("world-position", vec![]),
        ("world-rotation", vec![]),
        ("world-scale", vec![]),
    ]);
    let output = record(vec![
        field("role", keys(&["row", "camera", "global"])),
        field("property", id()),
        field("path", path()),
        field("mode", keys(&["linear", "rotation", "angular", "step"])),
        field("from", path()),
        field("to", path()),
    ]);
    let animation = record(vec![
        field("role", path()),
        optional("target", path()),
        field("property", path()),
        optional("progress", path()),
        optional("blend", path()),
        field("outputs", list(1, 128, output)),
    ]);
    record(vec![
        field("views", list(1, super::super::MAX_VIEWS, view)),
        field("reviewView", id()),
        optional("collection", path()),
        optional("spatial", spatial),
        optional("surface", surface),
        optional("camera", camera),
        optional("animation", animation),
        optional(
            "duplicateIndex",
            record(vec![
                field("collection", path()),
                field("key", path()),
                optional("parent", path()),
                optional("rowLink", path()),
                field("entries", path()),
                field("entryTarget", path()),
                field("entryKey", path()),
                optional(
                    "exclusions",
                    record(vec![field("collection", path()), field("key", path())]),
                ),
            ]),
        ),
        optional(
            "duplicateKeys",
            record(vec![optional("row", path()), optional("track", path())]),
        ),
        optional(
            "duplicateRows",
            list(
                1,
                16,
                record(vec![
                    field("collection", path()),
                    field("owner", path()),
                    optional("key", path()),
                ]),
            ),
        ),
        field("uniforms", list(0, 128, path())),
        optional(
            "uniformChoices",
            list(
                1,
                128,
                record(vec![field("path", path()), field("keys", list(1, 64, id()))]),
            ),
        ),
        optional(
            "optionalUniforms",
            list(
                1,
                128,
                record(vec![
                    field("path", path()),
                    field("fallback", list(4, 4, Schema::Number { min: None, max: None })),
                ]),
            ),
        ),
        optional("rasterInputs", list(1, 15, path())),
        field("columns", list(0, 128, column)),
        field("instancesPerRow", Schema::Integer { min: 1, max: 4_194_304 }),
        optional("drawEmpty", Schema::Boolean),
    ])
}

fn value() -> Schema {
    let number = || Schema::Number { min: None, max: None };
    let mut choices = Vec::new();
    for (name, ty) in [
        ("bool", Schema::Boolean),
        (
            "int",
            Schema::Integer {
                min: i32::MIN.into(),
                max: i32::MAX.into(),
            },
        ),
        ("float", number()),
        ("str", string(8192)),
        ("enum", string(256)),
        ("vec2", list(2, 2, number())),
        ("vec3", list(3, 3, number())),
        ("color", list(4, 4, number())),
    ] {
        choices.push((name, vec![field("value", ty)]));
    }
    union(choices)
}

fn changes(rename: bool, bind: bool) -> Schema {
    let address = || record(vec![field("handle", id()), field("fields", list(0, 16, id()))]);
    let mut operations = vec![
        (
            "create",
            vec![
                field("handle", id()),
                field("parent", address()),
                field("branch", keys(&["row", "folder"])),
                field("label", string(128)),
            ],
        ),
        ("set", vec![field("at", address()), field("value", value())]),
        ("reference", vec![field("at", address()), optional("target", address())]),
        (
            "move",
            vec![
                field("handle", id()),
                field("parent", address()),
                optional("after", id()),
            ],
        ),
        (
            "enable",
            vec![field("at", address()), field("enabled", Schema::Boolean)],
        ),
        ("delete", vec![field("handle", id())]),
    ];
    if rename {
        operations.push(("rename", vec![field("handle", id()), field("label", string(128))]));
    }
    if bind {
        operations.push(("bind", vec![field("anchor", address()), field("member", address())]));
    }
    list(0, 4096, union(operations))
}

/// The package returns data. Approval and session identities are host-owned.
pub fn result() -> SchemaDocument {
    proposal_result(false, false, false, false, false)
}

pub(super) fn proposal_result(
    rename: bool,
    bind: bool,
    metadata: bool,
    constraint_diagnostics: bool,
    append: bool,
) -> SchemaDocument {
    let mut fields = vec![field("changes", changes(rename, bind))];
    if metadata {
        fields.push(review_metadata(constraint_diagnostics));
    }
    if append {
        fields.push(timeline_append());
    }
    document(record(fields))
}

pub fn outline_field() -> Field {
    let item = record(vec![
        field("key", id()),
        field("kind", id()),
        field("label", string(128)),
        field("description", string(512)),
        optional("option", id()),
    ]);
    optional(
        "outline",
        record(vec![field("summary", string(512)), field("items", list(1, 32, item))]),
    )
}

pub fn outline_proposal(mut proposal: SchemaDocument) -> SchemaDocument {
    if let Schema::Record { fields } = &mut proposal.root {
        fields.push(outline_field());
    }
    proposal
}

/// Add an optional staged review request to a generation proposal. The request
/// is required on nonempty drafts when the source opts into inspection.
pub fn inspected_generation_proposal(
    mut proposal: SchemaDocument,
    context: Schema,
    repair_context: Option<Schema>,
) -> SchemaDocument {
    if let Schema::Record { fields } = &mut proposal.root {
        let mut inspection = vec![
            field("context", context),
            optional(
                "sampling",
                record(vec![
                    field("subjects", list(0, MAX_POSE_SELECTION as u32, id())),
                    field("timesNs", list(1, MAX_GENERATION_SAMPLES, string(20))),
                ]),
            ),
        ];
        if let Some(repair_context) = repair_context {
            inspection.push(optional("repairContext", repair_context));
        }
        fields.push(optional("inspection", record(inspection)));
    }
    proposal
}

/// Local input for the publisher that reviews a privately staged draft.
pub fn generation_inspection_input(context: Schema) -> SchemaDocument {
    let number = || Schema::Number { min: None, max: None };
    let vector = |len| list(len, len, number());
    let bounds = record(vec![field("min", vector(3)), field("max", vector(3))]);
    let pose = record(vec![
        field("atNs", string(20)),
        field(
            "selection",
            list(
                0,
                MAX_POSE_SELECTION as u32,
                record(vec![
                    field("handle", id()),
                    field("active", Schema::Boolean),
                    field("origin", vector(3)),
                    field("pin", vector(3)),
                    field("rotation", vector(4)),
                    field("scale", number()),
                    optional("localAngles", vector(3)),
                    optional("bounds", bounds),
                ]),
            ),
        ),
        optional(
            "camera",
            record(vec![
                field("eye", vector(3)),
                field("target", vector(3)),
                field("roll", number()),
                optional("fov", number()),
                optional("focus", number()),
            ]),
        ),
    ]);
    document(record(vec![
        field("context", context),
        field(
            "observations",
            record(vec![
                field("snapshot", record(snapshot_fields(true))),
                extent(),
                optional("reviewView", id()),
                optional("timeline", snapshot_timing()),
                optional("poseSamples", list(1, MAX_GENERATION_SAMPLES, pose)),
            ]),
        ),
    ]))
}

/// Blocking errors and advisory findings from the staged draft.
pub fn generation_inspection_result() -> SchemaDocument {
    let mut fields = diagnostic_fields(&["info", "warning", "error"]);
    fields.push(optional("constraint", Schema::Boolean));
    document(record(vec![field("diagnostics", list(0, 256, record(fields)))]))
}

/// Further sample times bounded by the initial observation interval.
pub fn generation_refinement_result() -> SchemaDocument {
    document(record(vec![field(
        "timesNs",
        list(0, MAX_GENERATION_SAMPLES, string(20)),
    )]))
}

fn timeline_append() -> Field {
    let frame = || Schema::Integer {
        min: 0,
        max: 9_007_199_254_740_991,
    };
    let clip = record(vec![
        field("handle", id()),
        field("label", string(128)),
        field("startFrame", frame()),
        field("endFrame", frame()),
    ]);
    optional(
        "timelineAppend",
        list(
            1,
            16,
            record(vec![
                field("handle", id()),
                field("label", string(128)),
                field("clips", list(1, MAX_TIMELINE_CLIPS, clip)),
            ]),
        ),
    )
}

fn review_metadata(constraint_diagnostics: bool) -> Field {
    let replacement = record(vec![field("removed", id()), field("added", id())]);
    let resolution = record(vec![
        field("at", record(vec![field("handle", id()), field("fields", path())])),
        field("decision", keys(&["keep-local", "accept-generated", "detach"])),
    ]);
    let mut diagnostic = diagnostic_fields(&["info", "warning", "error"]);
    if constraint_diagnostics {
        diagnostic.push(optional("constraint", Schema::Boolean));
    }
    optional(
        "review",
        record(vec![
            optional("replacements", list(1, 256, replacement)),
            optional("overrides", list(1, 256, resolution)),
            optional("diagnostics", list(1, 256, record(diagnostic))),
        ]),
    )
}

fn diagnostic_fields(severities: &[&str]) -> Vec<Field> {
    vec![
        field("code", id()),
        field("severity", keys(severities)),
        optional("subjects", list(1, 16, id())),
        optional("time", diagnostic_time()),
        field("expected", string(512)),
        field("actual", string(512)),
        optional("remedy", string(512)),
    ]
}

pub(in crate::media::extensions) fn inspection_result() -> SchemaDocument {
    document(record(vec![field(
        "diagnostics",
        list(0, 256, record(diagnostic_fields(&["info", "warning"]))),
    )]))
}

pub(in crate::media::extensions) fn reviewed_menu() -> SchemaDocument {
    let number = || Schema::Number { min: None, max: None };
    let integer = || Schema::Integer {
        min: i64::from(i32::MIN),
        max: i64::from(i32::MAX),
    };
    let base = || {
        vec![
            field("key", id()),
            field("label", string(128)),
            field("required", Schema::Boolean),
        ]
    };
    let numeric = |value: Schema, units: &[&str]| {
        [
            base(),
            vec![
                field("unit", keys(units)),
                field("min", value.clone()),
                field("max", value.clone()),
                optional("default", value),
            ],
        ]
        .concat()
    };
    let inputs = || {
        list(
            0,
            16,
            union(vec![
                ("number", numeric(number(), &["m", "deg", "s", "scalar"])),
                ("integer", numeric(integer(), &["m", "deg", "s", "scalar"])),
                ("vector", numeric(list(3, 3, number()), &["m", "deg", "direction"])),
                (
                    "color",
                    [base(), vec![optional("default", list(4, 4, number()))]].concat(),
                ),
                ("bool", [base(), vec![optional("default", Schema::Boolean)]].concat()),
                (
                    "enum",
                    [
                        base(),
                        vec![field("choices", list(1, 8, id())), optional("default", id())],
                    ]
                    .concat(),
                ),
                (
                    "reference",
                    [
                        base(),
                        vec![field(
                            "choices",
                            list(0, 64, record(vec![field("key", id()), field("label", string(128))])),
                        )],
                    ]
                    .concat(),
                ),
            ]),
        )
    };
    let option = record(vec![
        field("key", string(256)),
        field("label", string(128)),
        optional("source", string(192)),
        optional("detail", string(512)),
        field("inputs", inputs()),
    ]);
    document(record(vec![field(
        "groups",
        list(
            1,
            8,
            record(vec![
                field("key", id()),
                field("label", string(128)),
                field("limit", Schema::Integer { min: 1, max: 16 }),
                optional("targetGroup", id()),
                optional(
                    "targets",
                    list(0, 64, record(vec![field("key", id()), field("label", string(128))])),
                ),
                field("inputs", inputs()),
                field("options", list(0, 64, option)),
            ]),
        ),
    )]))
}

fn diagnostic_time() -> Schema {
    record(vec![field("startNs", string(20)), field("lengthNs", string(20))])
}

/// Optional `repair` field for an opted-in preflight method.
pub fn repair_input() -> Field {
    repair_input_for(false)
}

/// Repair input for a proposal policy that declares bidirectional bindings.
pub fn binding_repair_input() -> Field {
    repair_input_for(true)
}

/// Repair input paired with the local context of the retained inspected draft.
pub fn inspected_repair_input(bind: bool, context: Schema) -> Field {
    let mut repair = repair_input_for(bind);
    if let Schema::Record { fields } = &mut repair.schema {
        fields.push(optional("inspectionContext", context));
    }
    repair
}

pub(super) fn repair_input_for(bind: bool) -> Field {
    let diagnostic = record(vec![
        field("code", id()),
        field("severity", keys(&["info", "warning", "error"])),
        field("constraint", Schema::Boolean),
        field("source", string(256)),
        field("subjects", list(0, 16, id())),
        optional("time", diagnostic_time()),
        field("expected", string(2048)),
        field("actual", string(2048)),
        optional("remedy", string(2048)),
    ]);
    optional(
        "repair",
        record(vec![
            field("changes", changes(true, bind)),
            field("diagnostics", list(1, MAX_REPAIR_DIAGNOSTICS, diagnostic)),
            field(
                "omittedDiagnostics",
                Schema::Integer {
                    min: 0,
                    max: i64::from(u32::MAX),
                },
            ),
        ]),
    )
}

fn extent() -> Field {
    let number = || Schema::Number { min: None, max: None };
    field(
        "extent",
        record(vec![field("width", number()), field("height", number())]),
    )
}

fn snapshot_timing() -> Schema {
    record(vec![
        field("fps", Schema::Number { min: None, max: None }),
        field("durationNs", string(32)),
        field("atNs", string(32)),
    ])
}

fn snapshot_fields(staged: bool) -> Vec<Field> {
    let address = || record(vec![field("handle", id()), field("fields", list(0, 16, id()))]);
    let number = || Schema::Number { min: None, max: None };
    let unit = || string(32);
    let label = || string(1024);
    let vector = |len| vec![field("value", list(len, len, number()))];
    let mut item = vec![
        field("handle", id()),
        field("label", label()),
        field("enabled", Schema::Boolean),
        field("branch", keys(&["root", "row", "folder"])),
        optional("parent", address()),
        optional("root", keys(ROOTS)),
        optional("schema", string(192)),
        optional("ownerLabel", label()),
        optional("timeNs", unit()),
        optional("startNs", unit()),
        optional("lengthNs", unit()),
    ];
    if staged {
        item.push(field("effectiveEnabled", Schema::Boolean));
        item.push(optional("layerLabel", label()));
    }
    let value = union(vec![
        ("bool", vec![field("value", Schema::Boolean)]),
        (
            "int",
            vec![field(
                "value",
                Schema::Integer {
                    min: i64::from(i32::MIN),
                    max: i64::from(i32::MAX),
                },
            )],
        ),
        ("float", vec![field("value", number())]),
        ("str", vec![field("value", string(65536))]),
        ("enum", vec![field("value", id())]),
        ("vec2", vector(2)),
        ("vec3", vector(3)),
        ("color", vector(4)),
        (
            "reference",
            vec![optional("target", address()), optional("unavailable", Schema::Boolean)],
        ),
    ]);
    vec![
        field("items", list(0, 4096, record(item))),
        field(
            "fields",
            list(
                0,
                4096,
                record(vec![
                    field("at", address()),
                    field("label", label()),
                    field("value", value),
                    field("readOnly", Schema::Boolean),
                ]),
            ),
        ),
    ]
}

/// Local input for the publisher. It describes only the scoped proposal
/// roots using local handles and typed values.
pub fn snapshot() -> Schema {
    let mut fields = snapshot_fields(false);
    fields.extend([
        field("selected", list(0, 4096, id())),
        field("operations", list(1, OPERATIONS.len() as u32, keys(OPERATIONS))),
        extent(),
        optional("reviewView", id()),
        optional("timeline", snapshot_timing()),
    ]);
    record(fields)
}

pub fn request() -> SchemaDocument {
    let session = || field("session", string(128));
    let review = || field("review", string(128));
    document(union(vec![
        ("begin", vec![]),
        (
            "preview",
            vec![
                session(),
                field("changes", changes(true, true)),
                review_metadata(true),
                timeline_append(),
            ],
        ),
        ("inspect", vec![review()]),
        ("apply", vec![review()]),
        ("discard", vec![session()]),
        ("cancel-repair", vec![session()]),
    ]))
}
