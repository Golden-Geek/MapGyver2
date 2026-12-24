use golden_core::{
    app::{create_new_project_engine, extension_releases::ReleaseSession},
    application::ProductionRuntime,
    extensions::{ArchiveLimits, InstallInput, InstallTarget, PackageId, PackageProvenance, PackageStore},
    ui_sync::UiProjectFileSpec,
};
use mapgyver::app::{AppNode, official_catalog};
use serde_json::Value;

fn registrations() -> Vec<PackageId> {
    let policy: Value = serde_json::from_str(include_str!("../../../catalog/releases.json")).unwrap();
    policy["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|registration| registration["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn shipped_catalog_survives_a_corrupt_local_cache() {
    let dir = tempfile::tempdir().unwrap();
    let seed = official_catalog::open().unwrap().snapshot();
    let mut invalid = seed.envelope().to_vec();
    let offset = invalid.len() - 12;
    invalid[offset] ^= 1;
    std::fs::write(dir.path().join("extension-catalog-v1.json"), invalid).unwrap();
    let loaded = official_catalog::open().unwrap().with_cache_dir(dir.path()).snapshot();
    assert_eq!(loaded.envelope(), seed.envelope());
    assert!(!registrations().is_empty());
    for id in registrations() {
        let (source, _) = loaded.lookup(&id).unwrap();
        assert!(matches!(source, PackageProvenance::Official { .. }));
    }
}

#[test]
#[ignore = "fetch each public release and resolve it against the current Windows host"]
fn published_releases_resolve_from_clean_profiles() {
    let index = official_catalog::open().unwrap().snapshot();
    for package in registrations() {
        let (_, releases) = index.lookup(&package).unwrap();
        for release in releases {
            let dir = tempfile::tempdir().unwrap();
            let store = PackageStore::open(dir.path(), ArchiveLimits::default()).unwrap();
            let runtime = ProductionRuntime::with_extension_store(
                create_new_project_engine::<AppNode>().unwrap(),
                UiProjectFileSpec::default(),
                Some(store),
            )
            .unwrap();
            let manager = runtime.extensions();
            let (epoch, snapshot) = manager.installation_snapshot().unwrap();
            assert!(snapshot.artifacts().is_empty());
            let registry = runtime.extension_registry();
            let builtins: Vec<_> = registry.builtin_implementations().collect();
            let target = InstallTarget::Official {
                package: package.clone(),
                version: Some(release.version().clone()),
            };
            let mut session = ReleaseSession::new(Default::default()).unwrap();
            let solution = tauri::async_runtime::block_on(session.solve(
                InstallInput {
                    host: registry.description(),
                    builtins: &builtins,
                    profile: snapshot.profile(),
                    installed: snapshot.artifacts(),
                    target: &target,
                    local: None,
                    optional: &Default::default(),
                    limits: Default::default(),
                },
                Some(&index),
            ))
            .unwrap();
            let review = manager.plan_installation(epoch, snapshot, solution).unwrap();
            let root = review
                .items
                .iter()
                .find(|row| row.selection.package == package)
                .unwrap();
            assert_eq!(Some(root.selection.digest), release.digest());
            assert_eq!(&root.provenance, release.provenance());
            assert_eq!(&root.version, release.version());
            println!(
                "Reviewed {package} {} via {} requests",
                root.version,
                session.progress().borrow().requests
            );
            manager.cancel_installation(review.plan).unwrap();
            assert!(manager.status().installed.is_empty());
        }
    }
}
