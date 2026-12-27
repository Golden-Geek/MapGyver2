use std::{
    fs,
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    app::{
        create_new_project_engine,
        extension_releases::{DownloadLimits, OfficialIndex, ReleaseSession},
    },
    application::ProductionRuntime,
    extensions::{
        ArchiveLimits, ContractResult, DiagnosticCode, GitRepository, InstallAction, InstallInput, InstallPlanReview,
        InstallTarget, PackageApproval, PackageArtifact, PackageId, PackageProvenance, PackageStore, PackageVersion,
        PermissionScope,
    },
    ui_sync::UiProjectFileSpec,
};
use mapgyver::app::{AppNode, official_catalog};
use serde_json::Value;

fn registrations(index: &OfficialIndex) -> Vec<PackageId> {
    let envelope: Value = serde_json::from_slice(index.envelope()).unwrap();
    let payload = STANDARD.decode(envelope["payload"].as_str().unwrap()).unwrap();
    let catalog: Value = serde_json::from_slice(&payload).unwrap();
    catalog["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|registration| {
            registration["apps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|app| app.as_str() == Some("mapgyver"))
        })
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
    std::fs::write(dir.path().join("extension-catalog-library-v1.json"), invalid).unwrap();
    let loaded = official_catalog::open().unwrap().with_cache_dir(dir.path()).snapshot();
    assert_eq!(loaded.envelope(), seed.envelope());
    let registered = registrations(&loaded);
    assert!(!registered.is_empty());
    for id in registered {
        let (source, _) = loaded.lookup(&id).unwrap();
        assert!(matches!(source, PackageProvenance::Official { .. }));
    }
}

#[test]
#[ignore = "fetch each public release and resolve it against the current Windows host"]
fn published_releases_resolve_from_clean_profiles() {
    let index = official_catalog::open().unwrap().snapshot();
    for package in registrations(&index) {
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
    let git_index = staging_index("git-profile.json");
    let official_index = staging_index("official-profile.json");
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
    let mut discovery = ReleaseSession::new(Default::default()).unwrap();
    let releases = tauri::async_runtime::block_on(discovery.enumerate(&mechanisms_url)).unwrap();
    for (index, review) in [(&git_index, git), (&official_index, official)] {
        assert_eq!(review.target, profiles);
        assert_eq!(review.items.len(), 3);
        let mechanism = review
            .items
            .iter()
            .find(|item| item.selection.package == mechanisms)
            .unwrap();
        let advertised = releases
            .iter()
            .find(|release| release.version() == &mechanism.version)
            .unwrap();
        let archive = tauri::async_runtime::block_on(discovery.fetch(advertised, Some(&mechanisms))).unwrap();
        assert_eq!(mechanism.selection.digest, archive.digest());
        let [previs_dependency] = archive.manifest().dependencies.as_slice() else {
            panic!("the selected Mechanism Kit must have one dependency");
        };
        assert_eq!(previs_dependency.id, previs);
        assert!(!previs_dependency.optional);
        for item in &review.items {
            let id = &item.selection.package;
            if id != &mechanisms {
                let registration = policy["packages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["id"].as_str() == Some(id.as_str()))
                    .unwrap();
                let release = &registration["releases"][0];
                assert_eq!(item.version.to_string(), release["version"].as_str().unwrap());
                assert_eq!(item.selection.digest.to_string(), release["sha256"].as_str().unwrap());
            }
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
                "studio.previs" => (&mechanisms, previs_dependency.range.clone()),
                "lab.mechanisms" => (&profiles, "^1.0.0-alpha.1".parse().unwrap()),
                "lab.sections" => {
                    assert!(item.direct);
                    assert!(item.required_by.is_empty());
                    continue;
                }
                other => panic!("Unexpected package {other}"),
            };
            assert!(!item.direct);
            assert_eq!(item.required_by.len(), 1);
            assert_eq!(item.required_by[consumer], range);
            assert!(range.matches(&item.version));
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

#[test]
#[ignore = "generate the staging catalogs with tools/release/tests/previs-staging-catalog.mjs"]
fn previs_preview_releases_activate_and_remove_in_clean_profiles() {
    let git_index = staging_index("git-profile.json");
    let official_index = staging_index("official-profile.json");
    let sections: PackageId = "lab.sections".parse().unwrap();
    let mechanism: PackageId = "lab.mechanisms".parse().unwrap();
    let previs: PackageId = "studio.previs".parse().unwrap();
    let organic: PackageId = "lab.organic-growth".parse().unwrap();
    let preview: PackageVersion = "1.0.0-alpha.1".parse().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let editor_profiles = std::env::var_os("MAPGYVER_TEST_PREVIS_PROFILES").map(PathBuf::from);
    if let Some(path) = &editor_profiles {
        fs::create_dir(path).unwrap();
    }
    let archive_path = directory.path().join("profiles.golden-extension");
    let release = &official_index.lookup(&sections).unwrap().1[0];
    let mut download = ReleaseSession::new(Default::default()).unwrap();
    let artifact = tauri::async_runtime::block_on(download.fetch(release, Some(&sections))).unwrap();
    std::fs::write(&archive_path, artifact.archive_bytes()).unwrap();

    for (name, index, target) in [
        (
            "git",
            &git_index,
            InstallTarget::Git {
                url: "https://github.com/Golden-Geek/PrevisSections".parse().unwrap(),
                version: Some(preview.clone()),
            },
        ),
        (
            "official",
            &official_index,
            InstallTarget::Official {
                package: sections.clone(),
                version: Some(preview.clone()),
            },
        ),
        ("file", &git_index, InstallTarget::LocalFile {}),
    ] {
        let profile = directory.path().join(name);
        let store = open_store(&profile);
        let runtime = open_runtime(open_store(&profile));
        let manager = runtime.extensions();
        let mut session = ReleaseSession::new(Default::default()).unwrap();
        let local = matches!(target, InstallTarget::LocalFile {})
            .then(|| PackageArtifact::read(fs::File::open(&archive_path).unwrap(), ArchiveLimits::default()).unwrap());
        let review = plan_install(&runtime, Some(index), &mut session, &target, local.as_ref()).unwrap();
        assert_eq!(
            review
                .items
                .iter()
                .map(|row| row.selection.package.as_str())
                .collect::<Vec<_>>(),
            ["studio.previs", "lab.mechanisms", "lab.sections"]
        );
        if local.is_some() {
            assert_eq!(review.items[2].provenance, PackageProvenance::LocalFile {});
        }
        let before = store.profile().unwrap();
        let epoch = manager.status().epoch;
        assert!(before.installed.is_empty());
        assert!(
            review
                .items
                .iter()
                .any(|row| row.permissions.iter().any(|need| need.required))
        );
        let denied: Vec<_> = review
            .items
            .iter()
            .map(|item| PackageApproval {
                selection: item.selection.clone(),
                grants: Default::default(),
                reenable: false,
            })
            .collect();
        assert_eq!(
            manager
                .prepare_installation(review.plan, &denied, &[])
                .err()
                .unwrap()
                .code,
            DiagnosticCode::PermissionDenied
        );
        assert_eq!(store.profile().unwrap(), before);
        assert!(manager.status().active.is_empty());
        approve_and_publish(&runtime, &store, &review);
        let status = manager.status();
        assert_eq!(status.epoch.get(), epoch.get() + 1);
        assert_eq!(status.active.len(), 3);
        for item in &review.items {
            assert_eq!(status.active[&item.selection.package].selection, item.selection);
            assert_eq!(status.locked[&item.selection.package].provenance, item.provenance);
        }
        if let Some(path) = &editor_profiles {
            copy_profile(&profile, &path.join(format!("{name}-installed")), &store);
        }
        assert_eq!(
            manager.review_installation(review.plan).unwrap_err().code,
            DiagnosticCode::StaleGeneration
        );

        let mut offline = ReleaseSession::new(DownloadLimits {
            requests: 0,
            ..Default::default()
        })
        .unwrap();
        let repair = plan_install(
            &runtime,
            Some(index),
            &mut offline,
            &InstallTarget::Repair {
                package: sections.clone(),
            },
            None,
        )
        .unwrap();
        assert!(repair.items.iter().all(|row| row.action == InstallAction::Reuse));
        assert_eq!(offline.progress().borrow().requests, 0);
        manager.cancel_installation(repair.plan).unwrap();
        println!(
            "{name}: confirmed the complete dependency chain, rejected denial and stale approval, reviewed repair with zero network requests"
        );

        let organic_target = InstallTarget::Official {
            package: organic.clone(),
            version: Some(preview.clone()),
        };
        let mut interrupted = ReleaseSession::new(DownloadLimits {
            bytes: 1,
            ..Default::default()
        })
        .unwrap();
        let before = store.profile().unwrap();
        assert!(plan_install(&runtime, Some(index), &mut interrupted, &organic_target, None).is_err());
        assert!(interrupted.progress().borrow().requests > 0);
        assert_eq!(store.profile().unwrap(), before);
        assert_eq!(manager.status().active, status.active);
        let other = plan_install(&runtime, Some(index), &mut session, &organic_target, None).unwrap();
        assert!(
            other
                .items
                .iter()
                .filter(|row| row.selection.package != organic)
                .all(|row| row.action == InstallAction::Reuse)
        );
        approve_and_publish(&runtime, &store, &other);
        let shared = manager.status().active[&previs].clone();
        let cleanup = manager.plan_removal(&sections, false, false, true).unwrap();
        assert_eq!(
            cleanup.removal.as_ref().unwrap().changes().collect::<Vec<_>>(),
            [&sections, &mechanism],
        );
        let prepared = manager.prepare_installation(cleanup.plan, &[], &[]).unwrap();
        assert_eq!(manager.status().active.len(), 4);
        let remaining = manager.commit(prepared).unwrap();
        assert_eq!(remaining.active.len(), 2);
        assert_eq!(remaining.active[&previs], shared);
        assert!(!remaining.installed.contains_key(&sections));
        assert!(!remaining.installed.contains_key(&mechanism));
        drop(manager);
        drop(runtime);
        let restarted = open_runtime(open_store(&profile)).extensions().status();
        assert_eq!(restarted.confirmed_enabled, remaining.confirmed_enabled);
        assert_eq!(restarted.locked, remaining.locked);
        assert!(restarted.active.contains_key(&organic));
        if let Some(path) = &editor_profiles {
            copy_profile(&profile, &path.join(format!("{name}-cleaned")), &store);
        }
        println!(
            "{name}: download failure kept the confirmed graph, cleanup kept Previs and Branching Growth active after restart"
        );
    }
}

#[test]
#[ignore = "generate the staging catalogs with tools/release/tests/previs-staging-catalog.mjs"]
fn previs_update_requires_approval() {
    let production = official_catalog::open().unwrap().snapshot();
    let staging = staging_index("official-profile.json");
    let previs: PackageId = "studio.previs".parse().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let store = open_store(directory.path());
    let runtime = open_runtime(open_store(directory.path()));
    let manager = runtime.extensions();
    let mut session = ReleaseSession::new(Default::default()).unwrap();
    let initial = plan_install(
        &runtime,
        None,
        &mut session,
        &InstallTarget::Git {
            url: "https://github.com/Golden-Geek/Previs".parse().unwrap(),
            version: Some("0.28.0".parse().unwrap()),
        },
        None,
    )
    .unwrap();
    approve_and_publish(&runtime, &store, &initial);
    let previous = manager.status().active[&previs].clone();
    let before = store.profile().unwrap();
    let preview = InstallTarget::Update {
        package: previs.clone(),
        version: Some("0.30.0-alpha.22".parse().unwrap()),
    };
    assert!(plan_install(&runtime, Some(&staging), &mut session, &preview, None).is_err());
    assert_eq!(store.profile().unwrap(), before);
    let updated_version: PackageVersion = "0.29.0".parse().unwrap();
    let update = InstallTarget::Update {
        package: previs.clone(),
        version: Some(updated_version.clone()),
    };
    let cancelled = plan_install(&runtime, Some(&production), &mut session, &update, None).unwrap();
    assert_eq!(cancelled.items[0].action, InstallAction::ChangeVersion);
    manager.cancel_installation(cancelled.plan).unwrap();
    assert_eq!(store.profile().unwrap(), before);
    assert_eq!(manager.status().active[&previs], previous);
    let requests = session.progress().borrow().requests;
    let review = plan_install(&runtime, Some(&production), &mut session, &update, None).unwrap();
    assert_eq!(session.progress().borrow().requests, requests);
    approve_and_publish(&runtime, &store, &review);
    let confirmed = manager.status();
    assert_eq!(confirmed.active.len(), 1);
    assert_eq!(confirmed.active[&previs].selection, review.items[0].selection);
    assert_ne!(confirmed.active[&previs].selection, previous.selection);
    assert_eq!(confirmed.locked[&previs].version, updated_version);
    let (_, releases) = production.lookup(&previs).unwrap();
    let accepted = releases
        .iter()
        .find(|release| release.version() == &updated_version)
        .unwrap();
    assert_eq!(Some(confirmed.active[&previs].selection.digest), accepted.digest());
    println!(
        "Previs update: the stable root held back the preview, cancellation kept 0.28.0, retry used the cached 0.29.0 archive, approval activated its signed digest"
    );
}

fn copy_profile(source: &Path, destination: &Path, store: &PackageStore) {
    fs::create_dir(destination).unwrap();
    fs::create_dir(destination.join("content")).unwrap();
    fs::copy(source.join("profile.json"), destination.join("profile.json")).unwrap();
    for digests in store.profile().unwrap().installed.values() {
        for digest in digests {
            let archive = format!("content/{digest}.golden-extension");
            fs::copy(source.join(&archive), destination.join(&archive)).unwrap();
        }
    }
}

fn staging_index(name: &str) -> OfficialIndex {
    let staging = std::path::PathBuf::from(
        std::env::var_os("MAPGYVER_TEST_PREVIS_CATALOG").expect("Set MAPGYVER_TEST_PREVIS_CATALOG"),
    );
    let raw_key: [u8; 32] = STANDARD
        .decode(std::fs::read_to_string(staging.join("ed25519.pub")).unwrap().trim())
        .unwrap()
        .try_into()
        .unwrap();
    OfficialIndex::verify(&std::fs::read(staging.join(name)).unwrap(), &[raw_key]).unwrap()
}

fn open_store(path: &Path) -> PackageStore {
    PackageStore::open(path, ArchiveLimits::default()).unwrap()
}

fn open_runtime(store: PackageStore) -> ProductionRuntime<AppNode> {
    ProductionRuntime::with_extension_store(
        create_new_project_engine::<AppNode>().unwrap(),
        UiProjectFileSpec::default(),
        Some(store),
    )
    .unwrap()
}

fn approve_and_publish(runtime: &ProductionRuntime<AppNode>, store: &PackageStore, review: &InstallPlanReview) {
    let manager = runtime.extensions();
    let approvals: Vec<_> = review
        .items
        .iter()
        .map(|item| PackageApproval {
            selection: item.selection.clone(),
            grants: item
                .permissions
                .iter()
                .filter(|need| need.required || matches!(need.scope.as_str(), "scene-tools" | "provider-authoring"))
                .map(PermissionScope::from)
                .collect(),
            reenable: item.manually_disabled,
        })
        .collect();
    let before = store.profile().unwrap();
    let active = manager.status().active;
    let prepared = manager.prepare_installation(review.plan, &approvals, &[]).unwrap();
    assert_eq!(store.profile().unwrap(), before);
    assert_eq!(manager.status().active, active);
    let confirmed = manager.commit(prepared).unwrap();
    let durable = store.profile().unwrap();
    assert_eq!(confirmed.installed, durable.installed);
    assert_eq!(confirmed.confirmed_enabled, durable.enabled);
    assert!(!confirmed.active_but_unsaved);
}

fn plan_install(
    runtime: &ProductionRuntime<AppNode>,
    index: Option<&OfficialIndex>,
    session: &mut ReleaseSession,
    target: &InstallTarget,
    local: Option<&PackageArtifact>,
) -> ContractResult<InstallPlanReview> {
    let manager = runtime.extensions();
    let (epoch, snapshot) = manager.installation_snapshot()?;
    let registry = runtime.extension_registry();
    let builtins: Vec<_> = registry.builtin_implementations().collect();
    let solution = tauri::async_runtime::block_on(session.solve(
        InstallInput {
            host: registry.description(),
            builtins: &builtins,
            profile: snapshot.profile(),
            installed: snapshot.artifacts(),
            target,
            local,
            optional: &Default::default(),
            limits: Default::default(),
        },
        index,
    ))?;
    manager.plan_installation(epoch, snapshot, solution)
}

fn review_in_clean_profile(index: &OfficialIndex, target: InstallTarget) -> InstallPlanReview {
    let dir = tempfile::tempdir().unwrap();
    let runtime = open_runtime(open_store(dir.path()));
    let manager = runtime.extensions();
    assert!(manager.status().installed.is_empty());
    let mut session = ReleaseSession::new(Default::default()).unwrap();
    let review = plan_install(&runtime, Some(index), &mut session, &target, None).unwrap();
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
