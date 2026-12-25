use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    app::{
        create_new_project_engine,
        extension_releases::{OfficialIndex, ReleaseSession},
    },
    application::ProductionRuntime,
    extensions::{
        ArchiveLimits, GitRepository, InstallInput, InstallPlanReview, InstallTarget, PackageId, PackageProvenance,
        PackageStore,
    },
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
            let target = InstallTarget::Official {
                package: package.clone(),
                version: Some(release.version().clone()),
            };
            let review = review_in_clean_profile(&index, target);
            let root = review
                .items
                .iter()
                .find(|row| row.selection.package == package)
                .unwrap();
            assert_eq!(Some(root.selection.digest), release.digest());
            assert_eq!(&root.provenance, release.provenance());
            assert_eq!(&root.version, release.version());
        }
    }
}

#[test]
#[ignore = "generate the staging catalogs with tools/release/tests/previs-staging-catalog.mjs"]
fn previs_preview_releases_resolve_from_clean_profiles() {
    let staging = std::path::PathBuf::from(
        std::env::var_os("MAPGYVER_TEST_PREVIS_CATALOG").expect("Set MAPGYVER_TEST_PREVIS_CATALOG"),
    );
    let raw_key: [u8; 32] = STANDARD
        .decode(std::fs::read_to_string(staging.join("ed25519.pub")).unwrap().trim())
        .unwrap()
        .try_into()
        .unwrap();
    let load = |name| OfficialIndex::verify(&std::fs::read(staging.join(name)).unwrap(), &[raw_key]).unwrap();
    let git_index = load("git-profile.json");
    let official_index = load("official-profile.json");
    let policy: Value = serde_json::from_str(include_str!(
        "../../../tools/release/tests/fixtures/previs-releases.json"
    ))
    .unwrap();
    let profiles: PackageId = "lab.sections".parse().unwrap();
    let mechanisms: PackageId = "lab.mechanisms".parse().unwrap();
    let previs: PackageId = "studio.previs".parse().unwrap();
    let profiles_url: GitRepository = "https://github.com/Golden-Geek/PrevisSections".parse().unwrap();
    let mechanisms_url: GitRepository = "https://github.com/Golden-Geek/PrevisMechanisms".parse().unwrap();

    let git = review_in_clean_profile(
        &git_index,
        InstallTarget::Git {
            url: profiles_url.clone(),
            version: Some("1.0.0-alpha.1".parse().unwrap()),
        },
    );
    let official = review_in_clean_profile(
        &official_index,
        InstallTarget::Official {
            package: profiles.clone(),
            version: Some("1.0.0-alpha.1".parse().unwrap()),
        },
    );
    for (index, review) in [(&git_index, git), (&official_index, official)] {
        assert_eq!(review.target, profiles);
        assert_eq!(review.items.len(), 3);
        for item in &review.items {
            let id = &item.selection.package;
            let registration = policy["packages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"].as_str() == Some(id.as_str()))
                .unwrap();
            let release = &registration["releases"][0];
            assert_eq!(item.version.to_string(), release["version"].as_str().unwrap());
            assert_eq!(item.selection.digest.to_string(), release["sha256"].as_str().unwrap());
            assert!(item.optional.is_empty());
            match index.lookup(id) {
                Some((origin, _)) => assert_eq!(&item.provenance, origin),
                None => {
                    let url = if id == &profiles {
                        profiles_url.clone()
                    } else {
                        assert_eq!(id, &mechanisms);
                        mechanisms_url.clone()
                    };
                    assert_eq!(item.provenance, PackageProvenance::Git { url });
                }
            }
            let (consumer, range) = match id.as_str() {
                "studio.previs" => (&mechanisms, "^0.30.0-alpha.21"),
                "lab.mechanisms" => (&profiles, "^1.0.0-alpha.1"),
                "lab.sections" => {
                    assert!(item.direct);
                    assert!(item.required_by.is_empty());
                    continue;
                }
                other => panic!("Unexpected package {other}"),
            };
            assert!(!item.direct);
            assert_eq!(item.required_by.len(), 1);
            assert_eq!(item.required_by[consumer].to_string(), range);
        }
    }

    let publisher = review_in_clean_profile(
        &official_index,
        InstallTarget::Official {
            package: previs.clone(),
            version: Some("0.30.0-alpha.22".parse().unwrap()),
        },
    );
    assert_eq!(publisher.items.len(), 1);
    let item = &publisher.items[0];
    assert_eq!(item.selection.package, previs);
    assert!(item.optional.is_empty());
    assert!(item.direct);
    let (source, releases) = official_index.lookup(&previs).unwrap();
    assert_eq!(&item.provenance, source);
    assert_eq!(Some(item.selection.digest), releases[0].digest());
}

fn review_in_clean_profile(index: &OfficialIndex, target: InstallTarget) -> InstallPlanReview {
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
        Some(index),
    ))
    .unwrap();
    let review = manager.plan_installation(epoch, snapshot, solution).unwrap();
    println!(
        "Reviewed {:?} selecting {} with {} requests",
        target,
        review
            .items
            .iter()
            .map(|item| item.selection.package.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        session.progress().borrow().requests
    );
    manager.cancel_installation(review.plan).unwrap();
    assert!(manager.status().installed.is_empty());
    review
}
