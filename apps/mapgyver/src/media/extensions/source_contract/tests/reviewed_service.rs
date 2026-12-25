use super::*;
use serde_json::json;

fn policy() -> Policy {
    serde_json::from_value(json!({
        "roots":["settings","layer","clip"],
        "operations":["create","set","reference"],
        "reviewMetadata":true,"timelineAppend":true,
        "tools":[{"id":"compose","view":"edit","label":"Compose",
            "reviewedService":{"key":"lab.publisher.local@1","action":"compose",
                "menu":"menu",
                "inspection":{"method":"inspect","poseSamples":{"count":3,"spanSeconds":1}}}}]
    }))
    .unwrap()
}

fn service(policy: &Policy) -> ServiceDescriptor {
    let method = |id, output| {
        json!({
            "id":id,"handler":id,"scope":"local",
            "input":{"root":{"kind":"boolean"}},"output":output,
            "budget":{"maxInputBytes":2048,"maxOutputBytes":2048,"timeoutMs":1000}
        })
    };
    serde_json::from_value(json!({
        "owner":"lab.publisher","key":"lab.publisher.local@1","minor":0,
        "effect":"readOnly","cancellation":"cancel",
        "methods":[method("preflight", json!({"root":{"kind":"boolean"}})),
            method("compose", json!(policy.result_schema())),
            method("inspect", json!(schema::inspection_result())),
            method("menu", json!(schema::reviewed_menu()))]
    }))
    .unwrap()
}

#[test]
fn reviewed_service_requires_a_package_owned_action_and_advisory_inspection() {
    let policy = policy();
    let service = service(&policy);
    assert!(policy.validate(true, true).is_ok());
    assert!(policy.validate(true, false).unwrap_err().contains("spatial"));
    assert!(
        policy
            .validate_reviewed_services(&service.owner, std::slice::from_ref(&service))
            .is_ok()
    );
    assert!(
        policy
            .validate_reviewed_services(&"lab.other".parse().unwrap(), std::slice::from_ref(&service))
            .unwrap_err()
            .contains("package-owned")
    );

    let mut scoped_elsewhere = service.clone();
    scoped_elsewhere.methods[2].scope = "other".parse().unwrap();
    assert!(
        policy
            .validate_reviewed_services(&service.owner, &[scoped_elsewhere])
            .unwrap_err()
            .contains("share the action scope")
    );

    let mut wrong_result = service.clone();
    wrong_result.methods[1].output = wrong_result.methods[0].output.clone();
    assert!(
        policy
            .validate_reviewed_services(&service.owner, &[wrong_result])
            .unwrap_err()
            .contains("typed proposal")
    );

    let mut edit_during_inspection = service.clone();
    edit_during_inspection.methods[2].output = policy.result_schema();
    assert!(
        policy
            .validate_reviewed_services(&service.owner, &[edit_during_inspection])
            .unwrap_err()
            .contains("advisory diagnostics")
    );

    let mut untyped_menu = service.clone();
    untyped_menu.methods[3].output = untyped_menu.methods[0].output.clone();
    assert!(
        policy
            .validate_reviewed_services(&service.owner, &[untyped_menu])
            .unwrap_err()
            .contains("typed choices")
    );
}
