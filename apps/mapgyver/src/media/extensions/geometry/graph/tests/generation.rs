use crate::media::source_contract::{Policy, schema};
use serde_json::{Value, json};

pub(super) fn service(policy: &Policy) -> Value {
    let text = json!({"kind":"string","maxBytes":256});
    let prompt = json!({"kind":"string","maxBytes":8192});
    let number = json!({"kind":"number"});
    let capture = json!({"kind":"record","fields":[
        {"name":"lensSpeed","schema":number},
        {"name":"motorSpeed","schema":number},
        {"name":"duration","schema":number},
        {"name":"fps","schema":number},
        {"name":"frameSize","schema":{"kind":"record","fields":[
            {"name":"width","schema":number},{"name":"height","schema":number}
        ]}},
        {"name":"cues","schema":{"kind":"list","maxItems":1024,"item":{"kind":"record","fields":[
            {"name":"at","schema":number},{"name":"focusSpeed","schema":number},
            {"name":"travelSpeed","schema":number}
        ]}}},
        {"name":"snapshot","schema":schema::snapshot()},
        schema::repair_input(),
        {"name":"references","required":false,"schema":{"kind":"list","maxItems":8,"item":{
            "kind":"record","fields":[
                {"name":"caption","schema":prompt},
                {"name":"at","required":false,"schema":number}
            ]
        }}}
    ]});
    let local = json!({"kind":"record","fields":[
        {"name":"hinge","schema":text},{"name":"motion","schema":text},
        {"name":"summary","schema":prompt},{"name":"route","schema":text}
    ]});
    let route = json!({"kind":"record","fields":[
        {"name":"handle","schema":text},{"name":"contract","schema":text},
        {"name":"implementation","schema":text},{"name":"revision","schema":text}
    ]});
    let answer = json!({"kind":"record","fields":[
        {"name":"degrees","schema":{"kind":"integer","min":0,"max":170}}
    ]});
    let method = |id, input: Value, output: Value| {
        json!({
            "id":id,"handler":id,"scope":"plan","input":{"root":input},"output":{"root":output},
            "budget":{"maxInputBytes":196608,"maxOutputBytes":196608,"timeoutMs":400}
        })
    };
    let preflight = method(
        "preflight",
        capture,
        json!({"kind":"record","fields":[
            {"name":"request","schema":local},
            {"name":"routes","schema":{"kind":"list","maxItems":2,"item":route}}
        ]}),
    );
    let prepare = method(
        "prepare",
        local.clone(),
        json!({"kind":"record","fields":[
            {"name":"instructions","schema":text},{"name":"input","schema":prompt}
        ]}),
    );
    let finish = method("finish", answer.clone(), answer.clone());
    let mut compose = method(
        "compose-generation",
        json!({"kind":"record","fields":[
            {"name":"request","schema":local},{"name":"result","schema":answer}
        ]}),
        Value::Null,
    );
    compose["output"] = json!(policy.result_schema());
    json!({"owner":"lab.rig","key":"lab.rig.plan@1","minor":0,"effect":"readOnly",
        "cancellation":"cancel","methods":[preflight,prepare,finish,compose]})
}

pub(super) fn motion() -> Value {
    let number = json!({"root":{"kind":"integer","min":0,"max":180}});
    json!({"owner":"lab.rig","key":"lab.rig.motion@1","minor":0,"documentation":"Calibrate a rig angle.",
        "input":number,"output":number,"contribution":{"root":{"kind":"record","fields":[
            {"name":"summary","schema":{"kind":"string","maxBytes":128}}
        ]}},
        "participation":["provide"],"cardinality":"single","selection":"none","classes":["quickJs"],
        "permissions":[],"budget":{"maxInputBytes":64,"maxOutputBytes":64,"timeoutMs":400},
        "fallback":"rejectInvocation","preparation":"prepare","retirement":"cancel"})
}
