#![cfg(all(windows, target_arch = "x86_64", feature = "native-video"))]

use std::{
    env, fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use golden_core::{
    app::create_new_project_engine,
    application::ProductionRuntime,
    extensions::{
        ContractResult, DiagnosticCode, ExtensionChange, PackageSelection, PermissionKind, PermissionScope,
        PublishedServiceMethod,
    },
    transport::{UiServerConfig, UiServerShutdown, run_with_ui_server_config_and_ready},
};
use mapgyver::{
    app::AppNode,
    preview::{capture::capture_preview, protocol::PreviewSource},
};
use serde_json::{Value, json};

#[path = "fixtures/extension-control-health/process.rs"]
mod process;

const WAIT: Duration = Duration::from_secs(8);
const AUDIT: &str = "studio.payload-audit";
const CHECKSUM: &str = "studio.payload-audit.checksum@1";
const GUEST: &str = "studio.control-health";
const PROBE: &str = "studio.control-health.probe@1";

type Runtime = ProductionRuntime<AppNode>;

fn input(key: &str) -> PathBuf {
    fs::canonicalize(env::var_os(key).unwrap_or_else(|| panic!("Set {key}"))).unwrap()
}

fn enable(runtime: &Runtime, archive: &Path) {
    let manager = runtime.extensions();
    let selection = manager.stage_file(archive).unwrap();
    let review = manager.review_activation(&selection).unwrap();
    let scopes = review
        .proposed
        .manifest
        .permissions
        .iter()
        .filter(|need| need.kind != PermissionKind::NativeHelper)
        .map(PermissionScope::from)
        .collect();
    manager.approve_activation(&selection, review.epoch, &scopes).unwrap();
    if selection.package.as_str() == AUDIT {
        let (epoch, review) = manager.review_native_helper(&selection).unwrap();
        manager.approve_native_helper(&review, epoch).unwrap();
    }
    manager.apply(ExtensionChange::Enable { selection }).unwrap();
}

fn service(runtime: &Runtime, owner: &str, key: &str, method: &str) -> PublishedServiceMethod {
    let lease = runtime.extension_registry().lease(&owner.parse().unwrap()).unwrap();
    runtime
        .resolve_published_service_method(&lease, &key.parse().unwrap(), &method.parse().unwrap())
        .unwrap()
        .unwrap()
}

fn until<T>(budget: Duration, context: &str, mut observe: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = observe() {
            return value;
        }
        assert!(start.elapsed() < budget, "{context}");
        thread::sleep(Duration::from_millis(4));
    }
}

fn write(path: &Path, contents: &Value) {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(contents).unwrap()).unwrap();
    fs::rename(temporary, path).unwrap();
}

struct TestHost {
    shutdown: UiServerShutdown,
    thread: Option<thread::JoinHandle<std::io::Result<()>>>,
    driver: Option<Child>,
}

impl Drop for TestHost {
    fn drop(&mut self) {
        if let Some(driver) = &mut self.driver
            && driver.try_wait().ok().flatten().is_none()
        {
            let _ = driver.kill();
            let _ = driver.wait();
        }
        self.shutdown.request();
        if let Some(server) = self.thread.take() {
            let _ = server.join();
        }
    }
}

fn prepare_host(directory: &Path) -> (TestHost, Runtime) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap().to_string();
    drop(socket);
    let shutdown = UiServerShutdown::default();
    let config = UiServerConfig {
        bind_addr: address.clone(),
        shutdown: Some(shutdown.clone()),
        extension_profile: Some(directory.join("profile")),
        ..Default::default()
    };
    let (writer, reader) = mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        run_with_ui_server_config_and_ready(create_new_project_engine::<AppNode>().unwrap(), config, |runtime| {
            writer.send(runtime).unwrap();
            Ok(())
        })
    });
    let mut host = TestHost {
        shutdown,
        thread: Some(server),
        driver: None,
    };
    let runtime = reader.recv_timeout(WAIT).unwrap();
    enable(&runtime, &input("MAPGYVER_CONTROL_AUDIT"));
    enable(&runtime, &input("MAPGYVER_CONTROL_CUE"));
    enable(&runtime, &input("MAPGYVER_CONTROL_GUEST"));
    host.driver = Some(
        Command::new("node")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/headless/extension-control-health.mjs"))
            .arg(format!("http://{address}"))
            .arg(directory)
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    );
    (host, runtime)
}

fn control_sample(runtime: &Runtime, native_pid: u32) -> Value {
    let metrics = runtime.runtime_metrics();
    json!({
        "received": metrics.control_received,
        "applied": metrics.control_applied,
        "rejected": metrics.control_rejected,
        "queueDepth": metrics.control_queue_depth,
        "queuePeak": metrics.control_queue_peak,
        "applyNs": metrics.control_apply_ns,
        "waitNs": metrics.control_wait_ns,
        "processes": process::record(native_pid),
    })
}

fn measure(
    host: &mut TestHost,
    runtime: &Runtime,
    directory: &Path,
    lane: &str,
    blocker: Option<&PublishedServiceMethod>,
    native_pid: u32,
) -> Value {
    let observe = |name| {
        let path = directory.join(name);
        path.is_file().then_some(())
    };
    until(WAIT, "transport did not become ready", || {
        assert!(
            host.driver.as_mut().unwrap().try_wait().unwrap().is_none(),
            "transport driver exited"
        );
        observe(format!("{lane}-ready.json"))
    });
    let ready: Value =
        serde_json::from_slice(&fs::read(directory.join(format!("{lane}-ready.json"))).unwrap()).unwrap();
    let source: PreviewSource = serde_json::from_value(ready["preview"].clone()).unwrap();
    let before = control_sample(runtime, native_pid);
    let started = Instant::now();
    let pending = blocker.map(|method| {
        let lease = runtime.extension_registry().lease(&AUDIT.parse().unwrap()).unwrap();
        let waiting = runtime
            .subscribe_native_service_event(&lease, &CHECKSUM.parse().unwrap(), &"waiting".parse().unwrap())
            .unwrap();
        let call = runtime.start_published_service_method(method, b"true").unwrap();
        assert_eq!(
            until(Duration::from_secs(1), "native wait was never admitted", || waiting
                .try_receive()
                .unwrap()),
            json!(true)
        );
        let (result, pending) = mpsc::sync_channel::<ContractResult<Value>>(1);
        thread::spawn(move || {
            let _ = result.send(call.wait());
        });
        pending
    });
    let admitted_ms = started.elapsed().as_secs_f64() * 1000.0;
    let capture_started = Instant::now();
    runtime
        .capture_app(move |engine| capture_preview(engine, &[source], 4, 4).map(drop))
        .unwrap()
        .unwrap();
    let capture_ms = capture_started.elapsed().as_secs_f64() * 1000.0;
    write(&directory.join(format!("{lane}-go.json")), &json!(true));
    until(
        Duration::from_millis(1400),
        "transport did not progress inside the held request",
        || {
            assert!(
                host.driver.as_mut().unwrap().try_wait().unwrap().is_none(),
                "transport driver exited"
            );
            observe(format!("{lane}-done.json"))
        },
    );
    let client_done_ms = started.elapsed().as_secs_f64() * 1000.0;
    let after = control_sample(runtime, native_pid);
    let failure = pending.map(|result| {
        assert!(
            matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "request finished before transport progress"
        );
        let issue = result.recv_timeout(WAIT).unwrap().unwrap_err();
        assert!(
            issue.code == DiagnosticCode::Timeout || (lane == "guest" && issue.code == DiagnosticCode::GuestFault),
            "{lane} ended with {issue:?}"
        );
        // The nested timeout can settle just before the guest turn's own
        // deadline. With no remaining host work, the pending promise faults.
        assert!(started.elapsed() >= Duration::from_millis(1900));
        issue
    });
    json!({
        "before": before, "after": after, "admittedMs": admitted_ms, "previewCaptureMs": capture_ms,
        "clientDoneMs": client_done_ms,
        "failure": failure, "totalMs": started.elapsed().as_secs_f64() * 1000.0
    })
}

#[test]
#[ignore = "requires independent archives, Node and a fresh evidence directory"]
fn control_health_during_guest_and_native_waits() {
    let directory = PathBuf::from(env::var_os("MAPGYVER_CONTROL_EVIDENCE").expect("Set MAPGYVER_CONTROL_EVIDENCE"));
    fs::create_dir(&directory).unwrap();
    let directory = fs::canonicalize(directory).unwrap();
    let (mut host, runtime) = prepare_host(&directory);
    let audit = service(&runtime, AUDIT, CHECKSUM, "audit");
    let initial = runtime.invoke_published_service_method(&audit, b"true").unwrap();
    let pid = initial["pid"].as_u64().unwrap() as u32;
    let baseline = measure(&mut host, &runtime, &directory, "baseline", None, pid);
    let native = measure(
        &mut host,
        &runtime,
        &directory,
        "native",
        Some(&service(&runtime, AUDIT, CHECKSUM, "wait")),
        pid,
    );
    let guest = measure(
        &mut host,
        &runtime,
        &directory,
        "guest",
        Some(&service(&runtime, GUEST, PROBE, "park")),
        pid,
    );
    assert_eq!(
        runtime.invoke_published_service_method(&audit, b"true").unwrap(),
        initial
    );

    let guest_package = GUEST.parse().unwrap();
    if guest["failure"]["code"] == "guest_fault" {
        assert!(runtime.extension_registry().lease(&guest_package).is_none());
        let manager = runtime.extensions();
        let digest = manager.status().confirmed_enabled[&guest_package];
        manager
            .apply(ExtensionChange::Enable {
                selection: PackageSelection {
                    package: guest_package.clone(),
                    digest,
                },
            })
            .unwrap();
    }
    let started = Instant::now();
    let never = runtime
        .invoke_published_service_method(&service(&runtime, GUEST, PROBE, "never"), b"true")
        .unwrap_err();
    assert_eq!(never.code, DiagnosticCode::GuestFault);
    let bare_promise_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(started.elapsed() < Duration::from_millis(250));
    assert!(runtime.extension_registry().lease(&guest_package).is_none());
    assert_eq!(
        runtime.invoke_published_service_method(&audit, b"true").unwrap(),
        initial
    );
    let child = host.driver.as_mut().unwrap();
    let status = until(WAIT, "transport driver did not exit", || child.try_wait().unwrap());
    assert!(status.success());
    host.shutdown.request();
    host.thread.take().unwrap().join().unwrap().unwrap();
    write(
        &directory.join("runtime.json"),
        &json!({
            "result": "pass", "baseline": baseline, "native": native, "guest": guest,
            "barePromiseMs": bare_promise_ms, "barePromise": *never, "helper": initial
        }),
    );
}
