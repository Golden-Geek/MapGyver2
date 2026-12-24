fn field(id: &str, definition: Value) -> Value {
    json!({"id":id,"label":id,"definition":definition})
}

fn param(id: &str, default: ParamValue) -> Value {
    field(id, json!({"kind":"parameter","default":default}))
}

fn folder(id: &str, fields: Vec<Value>) -> Value {
    field(id, json!({"kind":"folder","fields":fields}))
}

fn collection(id: &str, fields: Vec<Value>) -> Value {
    field(
        id,
        json!({"kind":"collection","maxRows":64,"folderDepth":2,"rowCanBeDisabled":true,"fields":fields}),
    )
}

fn authored(id: &str, fields: Vec<Value>) -> Value {
    json!({"id":format!("lab.rig:{id}"),"label":id,"schema":1,"fields":fields})
}

fn rig_types() -> Vec<Value> {
    let point = |id| param(id, ParamValue::Vec3(0., 0., 0.));
    let scalar = |id| param(id, ParamValue::Float(1.));
    let reference = |id| param(id, ParamValue::Reference(NodeReference::empty()));
    let speed = |id| folder(id, vec![scalar("speed")]);
    let roles = ["row", "camera", "global"].map(|role| json!({"variant_id":role,"label":role,"value":{"Enum":role}}));
    let role = field(
        "role",
        json!({"kind":"parameter","default":{"Enum":"row"},"constraints":{"enum_options":roles}}),
    );
    vec![
        authored(
            "settings",
            vec![
                folder(
                    "lens",
                    vec![
                        point("eye"),
                        point("target"),
                        scalar("angle"),
                        scalar("speed"),
                        param("resolve", ParamValue::Bool(true)),
                    ],
                ),
                speed("motor"),
                collection(
                    "parts",
                    vec![
                        reference("parent"),
                        point("pivot"),
                        point("position"),
                        point("rotation"),
                        scalar("scale"),
                        point("center"),
                        point("dimensions"),
                        param("visible", ParamValue::Bool(false)),
                        param("label", ParamValue::Str("Bearing".into())),
                    ],
                ),
            ],
        ),
        authored("cue", vec![speed("focus"), speed("travel")]),
        authored("layer", vec![scalar("gain")]),
        authored(
            "clip",
            vec![collection(
                "tracks",
                vec![
                    role,
                    reference("target"),
                    param("property", ParamValue::Str("turn".into())),
                    point("start"),
                    point("end"),
                    scalar("low"),
                    scalar("high"),
                    field("curve", json!({"kind":"curve","enabled":true})),
                ],
            )],
        ),
    ]
}
