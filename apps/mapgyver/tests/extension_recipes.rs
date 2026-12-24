//! Install independent recipe packages in one running MapGyver host. No fixture
//! source or package bytes are linked into either executable.
use std::{env, fs, io, path::Path, process::Command, sync::mpsc, thread, time::Duration};

use golden_core::{
    app::create_new_project_engine,
    application::ProductionRuntime,
    extensions::{BindingTarget, DiagnosticCode, PublishedServiceMethod},
    transport::{ExtensionLaunchOperation, UiServerConfig, UiServerShutdown, run_with_ui_server_config_and_ready},
};
use mapgyver::app::AppNode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type Runtime = ProductionRuntime<AppNode>;
const APP: &str = env!("CARGO_BIN_EXE_MapGyver");
const PUBLISHER: &str = "studio.previs";
const KIT: &str = "lab.mechanisms";
const PANEL: &str = "lab.mechanisms:hinged-panel";
const PLINTH: &str = "lab.plinths:square";
const SLIM: &str = "lab.sections:slim";

fn digest(path: &Path) -> String {
    let mut sha = Sha256::new();
    io::copy(&mut fs::File::open(path).unwrap(), &mut sha).unwrap();
    format!("{:x}", sha.finalize())
}

fn build_archives(root: &Path) -> Value {
    let sdk = root.join("sdk");
    let output = Command::new(APP)
        .env("APPDATA", root.join("data"))
        .env("XDG_DATA_HOME", root.join("data"))
        .arg("--export-extension-sdk")
        .arg(&sdk)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new("node")
        .arg(workspace.join("extensions/previs/tests/recipes.mjs"))
        .arg(workspace.join("golden/packages/golden-extension-tool/cli.mjs"))
        .arg(sdk.join("sdk.json"))
        .arg(root.join("archives"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn method(runtime: &Runtime, owner: &str, service: &str, name: &str) -> PublishedServiceMethod {
    let lease = runtime.extension_registry().lease(&owner.parse().unwrap()).unwrap();
    runtime
        .resolve_published_service_method(&lease, &service.parse().unwrap(), &name.parse().unwrap())
        .unwrap()
        .unwrap()
}

fn exercise(runtime: &Runtime, root: &Path, packages: &Value) -> Value {
    let manager = runtime.extensions();
    let install = |name: &str| {
        manager
            .install_local_file(&root.join(format!("archives/{name}.golden-extension")))
            .unwrap()
    };
    let mut calls = Vec::new();
    let mut invoke = |owner: &str, name: &str, input: Value| {
        let service = if owner == PUBLISHER {
            "studio.previs.recipes@1"
        } else {
            "lab.mechanisms.profiles@1"
        };
        let handle = method(runtime, owner, service, name);
        let output = runtime
            .invoke_published_service_method(&handle, &serde_json::to_vec(&input).unwrap())
            .unwrap();
        calls.push(json!({"epoch":runtime.extension_registry().epoch(),"service":service,
            "method":name,"input":input,"output":output}));
        output
    };
    let missing = json!({"status":"error","code":"provider_unavailable"});
    let build = json!({"op":"build","widthM":1,"angleDeg":90,"durationS":1});
    let panel = json!({"route":PANEL,"request":build});
    let profiled = json!({"route":PANEL,"request":build,"childInput":"section"});
    let no_profile = json!({"status":"error","code":"select_one_provider"});
    let section = json!({"route":SLIM,"widthM":2});
    assert_eq!(invoke(PUBLISHER, "list", json!(true)), json!([]));
    assert_eq!(invoke(PUBLISHER, "run", panel.clone()), missing);
    let kit = install("mechanisms");
    assert_eq!(invoke(PUBLISHER, "list", json!(true)), json!([PANEL]));
    assert_eq!(invoke(KIT, "sample", section.clone()), missing);
    assert_eq!(invoke(PUBLISHER, "run", profiled.clone()), no_profile);
    let plinths = install("plinths");
    let sections = install("sections");
    let registry = runtime.extension_registry();
    let host = registry.description();
    let sdk_hash = digest(&root.join("sdk/sdk.json"));
    assert_eq!(host.digest().unwrap().to_string(), sdk_hash);
    let plan = registry.plan().unwrap();
    assert!(plan.blocked.is_empty());
    assert_eq!(plan.active.len(), 4);
    let publisher = &plan.active[&PUBLISHER.parse().unwrap()].selection;
    assert_eq!(json!(publisher.digest), packages["publisher"]);
    for (provider, owner, contract, name) in [
        (&kit, publisher, "studio.previs.recipe@1", "kit"),
        (&plinths, publisher, "studio.previs.recipe@1", "plinths"),
        (&sections, &kit, "lab.mechanisms.profile@1", "sections"),
    ] {
        assert_eq!(json!(provider.digest), packages[name]["authorTest"]["digest"]);
        let binding = plan.active[&provider.package]
            .feature_binding(&contract.parse().unwrap())
            .unwrap();
        assert!(binding.required);
        assert_eq!(
            binding.target,
            Some(BindingTarget::Package {
                selection: owner.clone()
            })
        );
    }
    let active = manager.status().active;
    assert_eq!(invoke(PUBLISHER, "list", json!(true)), json!([PANEL, PLINTH]));
    for (route, name) in [(PANEL, "kit"), (PLINTH, "plinths")] {
        let binding = plan
            .contributions
            .iter()
            .find(|entry| entry.key.implementation.to_string() == route)
            .unwrap();
        assert_eq!(
            binding.declaration.data.as_ref().unwrap(),
            &packages[name]["descriptor"]
        );
        let reply = invoke(PUBLISHER, "run", json!({"route":route,"request":build}));
        let expected = &packages[name]["authorTest"]["tests"][0]["actual"];
        assert_eq!(reply, json!({"status":"ok","result":expected}));
    }

    // The recipe uses the selected section inside the same publisher call.
    let mut assembled = packages["kit"]["authorTest"]["tests"][0]["actual"].clone();
    assembled["surfaces"][0]["dimensions"] = json!([1, 1.5, 0.02]);
    assert_eq!(
        invoke(PUBLISHER, "run", profiled.clone()),
        json!({"status":"ok","result":assembled})
    );

    // The independent profile service remains usable too.
    let slim = json!({"status":"ok","profile":{"heightM":3,"thicknessM":0.04}});
    assert_eq!(
        invoke(KIT, "sample", json!({"widthM":2})),
        json!({"status":"ok","profile":{"heightM":2,"thicknessM":0.06}})
    );
    assert_eq!(invoke(KIT, "sample", section.clone()), slim);
    assert_eq!(
        invoke(KIT, "reenter", json!(true)),
        json!({"code":"cycle","path":[KIT,KIT]})
    );

    // Dropping the admitted request cancels the caller. A fresh call on the same
    // worker must succeed and the cancellation must not replace any generation.
    let sample = method(runtime, KIT, "lab.mechanisms.profiles@1", "sample");
    let input = serde_json::to_vec(&section).unwrap();
    drop(runtime.start_published_service_method(&sample, &input).unwrap());
    assert_eq!(invoke(KIT, "sample", section.clone()), slim);
    assert_eq!(manager.status().active, active);
    manager.remove(&sections.package).unwrap();
    assert_eq!(invoke(PUBLISHER, "run", profiled), no_profile);
    assert_eq!(invoke(KIT, "sample", section.clone()), missing);

    // Retire the publisher before consuming a pending reply. This tests the
    // generation fence regardless of whether the worker has already finished.
    let sample = method(runtime, KIT, "lab.mechanisms.profiles@1", "sample");
    let pending = runtime
        .start_published_service_method(&sample, br#"{"widthM":2}"#)
        .unwrap();
    manager.remove(&kit.package).unwrap();
    let revoked = pending.wait().unwrap_err();
    assert_eq!(revoked.code, DiagnosticCode::StaleGeneration);
    assert_eq!(invoke(PUBLISHER, "list", json!(true)), json!([PLINTH]));
    assert_eq!(invoke(PUBLISHER, "run", panel), missing);
    assert_eq!(
        invoke(PUBLISHER, "run", json!({"route":PLINTH,"request":build})),
        json!({"status":"ok","result":packages["plinths"]["authorTest"]["tests"][0]["actual"]})
    );
    json!({
        "host":{"id":host.id,"build":host.build,"appSha256":digest(Path::new(APP)),
            "runtimeExeSha256":digest(&env::current_exe().unwrap()),"sdkSha256":sdk_hash},
        "epoch":registry.epoch(),"generations":active,"resolution":plan.active,"order":plan.prepare_order,
        "calls":calls,"cancellation":{"dropped":section,"retryOnSameGenerations":true,"retiredReply":revoked},
        "remaining":manager.status().active
    })
}

#[test]
#[ignore = "requires Node, the Golden archive and test tools, and the Previs submodule"]
fn independent_recipe_and_section_routes() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let packages = build_archives(root);
    let shutdown = UiServerShutdown::default();
    let config = UiServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        shutdown: Some(shutdown.clone()),
        extension_profile: Some(root.join("extensions")),
        extension_launch: vec![ExtensionLaunchOperation::Install(
            root.join("archives/publisher.golden-extension"),
        )],
        ..Default::default()
    };
    let (writer, reader) = mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        run_with_ui_server_config_and_ready(create_new_project_engine::<AppNode>().unwrap(), config, |runtime| {
            writer.send(runtime).unwrap();
            Ok(())
        })
    });
    let runtime = reader.recv_timeout(Duration::from_secs(30)).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exercise(&runtime, root, &packages)));
    shutdown.request();
    server.join().unwrap().unwrap();
    let report = result.unwrap_or_else(|failure| std::panic::resume_unwind(failure));
    if let Some(output) = env::var_os("MAPGYVER_TEST_RECIPE_REPORT") {
        fs::write(output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    }
}
