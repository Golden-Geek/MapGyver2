use super::*;
use golden_core::{
    app::{from_sparse_project_json, to_sparse_project_json_pretty},
    node::Node,
};

fn request(editor: ScreenEditorKind, selected: golden_core::node::NodeUuid) -> ScreenEditorQuery {
    ScreenEditorQuery {
        editor,
        selected: Some(selected),
        document: None,
        locked: None,
        retained: None,
        surface: None,
    }
}
fn read(engine: &mut AppEngine, query: ScreenEditorQuery) -> ScreenEditorPage {
    let ScreenEditResult::Editor { page } = apply(engine, ScreenEdit::InspectEditor { query }) else {
        panic!()
    };
    *page
}

#[test]
fn source_crop_parameter_selection_keeps_the_surface_owner_and_binding_without_authoring_changes() {
    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    let initial = read(&mut engine, request(ScreenEditorKind::Surface, reference.surface.0));
    let bindings = initial.parameters[0].clone();
    let history = engine.ui_history_state();
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    for selected in [bindings.crop_origin, bindings.crop_size, reference.surface.0] {
        let page = read(
            &mut engine,
            ScreenEditorQuery {
                document: Some(initial.document),
                retained: initial.target,
                ..request(ScreenEditorKind::Surface, selected)
            },
        );
        assert_eq!(page.target, initial.target);
        assert_eq!(page.surface.unwrap().reference, reference);
        assert_eq!(page.parameters.len(), 1);
        assert_eq!(page.parameters[0].crop_origin, bindings.crop_origin);
        assert_eq!(page.parameters[0].crop_size, bindings.crop_size);
        assert!(page.screen.unwrap().surfaces.is_empty());
    }
    assert_eq!(engine.ui_history_state(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
}

#[test]
fn editor_targets_follow_descendants_retain_unrelated_selection_and_honor_independent_locks() {
    let mut engine = fixture();
    let (a, surface_a) = create(&mut engine);
    let (b, _) = create(&mut engine);
    let unrelated = super::drop_sources::source(&mut engine).media.0;
    let id = engine.node_id_by_uuid(surface_a.surface.0).unwrap();
    let parameter_folder = engine.nodes.get(id).unwrap().node_data().first_child.unwrap();
    let selected = engine.nodes.get(parameter_folder).unwrap().node_data().meta.uuid;
    let first = read(&mut engine, request(ScreenEditorKind::Screen, selected));
    assert_eq!(first.screen.unwrap().id, a);
    assert_eq!(first.surface.unwrap().reference, surface_a);
    let mut query = ScreenEditorQuery {
        document: Some(first.document),
        retained: first.target,
        ..request(ScreenEditorKind::Screen, unrelated)
    };
    assert_eq!(read(&mut engine, query).screen.unwrap().id, a);
    query.selected = Some(b.0);
    assert_eq!(read(&mut engine, query).screen.unwrap().id, b);
    query.locked = first.target;
    assert_eq!(read(&mut engine, query).screen.unwrap().id, a);
    let source = read(&mut engine, request(ScreenEditorKind::Surface, selected));
    let mut source_query = ScreenEditorQuery {
        document: Some(source.document),
        retained: source.target,
        ..request(ScreenEditorKind::Surface, b.0)
    };
    assert_eq!(read(&mut engine, source_query).surface.unwrap().reference, surface_a);
    source_query.locked = first.target;
    assert!(!invoke(&mut engine, ScreenEdit::InspectEditor { query: source_query }).success);
    query.document = None;
    assert!(!invoke(&mut engine, ScreenEdit::InspectEditor { query }).success);
}

#[test]
fn locked_missing_targets_recover_through_undo_and_load_without_crossing_projects() {
    let mut engine = fixture();
    let (screen, reference) = create(&mut engine);
    for editor in [ScreenEditorKind::Screen, ScreenEditorKind::Surface] {
        let initial = read(&mut engine, request(editor, reference.surface.0));
        let mut query = ScreenEditorQuery {
            document: Some(initial.document),
            locked: initial.target,
            retained: initial.target,
            surface: Some(reference.surface),
            ..request(editor, reference.surface.0)
        };
        apply(&mut engine, ScreenEdit::RemoveSurface { reference });
        let missing = read(&mut engine, query);
        assert!(missing.surface.is_none());
        assert_eq!(missing.selected_surface, Some(reference.surface));
        assert_eq!(missing.screen.is_some(), editor == ScreenEditorKind::Screen);
        assert!(engine.undo().unwrap());
        assert_eq!(read(&mut engine, query).surface.unwrap().reference, reference);
        let saved = to_sparse_project_json_pretty(&engine).unwrap();
        let mut loaded = from_sparse_project_json::<crate::app::AppNode>(&saved).unwrap();
        loaded.apply_edits().unwrap();
        assert_eq!(read(&mut loaded, query).surface.unwrap().reference, reference);
        let mut other = fixture();
        assert!(!read(&mut other, query).document_matches);
        let (new, surface) = create(&mut other);
        query.selected = Some(surface.surface.0);
        assert!(!read(&mut other, query).document_matches);
        query.locked = None;
        assert_eq!(read(&mut other, query).screen.unwrap().id, new);
    }
    apply(&mut engine, ScreenEdit::RemoveScreen { screen });
    assert!(
        read(&mut engine, request(ScreenEditorKind::Screen, screen.0))
            .screen
            .is_none()
    );
}

#[test]
fn large_screen_pages_and_source_inspections_keep_selected_definitions_independent() {
    let mut engine = fixture();
    let (screen, mut selected) = create(&mut engine);
    let bottom = selected.surface;
    let mut off_target = Quad::default();
    for corner in &mut off_target.corners {
        corner.x += 1.0;
    }
    for _ in 0..130 {
        apply(
            &mut engine,
            ScreenEdit::ConfigureSurface {
                reference: selected,
                definition: SurfaceDefinition {
                    quad: off_target,
                    ..Default::default()
                },
            },
        );
        let ScreenEditResult::SurfaceCreated { reference } =
            apply(&mut engine, ScreenEdit::AddSurface { screen, label: None })
        else {
            panic!()
        };
        selected = reference;
    }
    apply(
        &mut engine,
        ScreenEdit::ReorderSurface {
            reference: selected,
            after: Some(bottom),
        },
    );
    let history = engine.ui_history_state();
    let page = read(&mut engine, request(ScreenEditorKind::Screen, selected.surface.0));
    assert_eq!(page.parameters.len(), 129);
    assert!(
        page.parameters
            .iter()
            .any(|binding| binding.surface == selected.surface)
    );
    for binding in &page.parameters {
        for uuid in [binding.crop_origin, binding.crop_size, binding.opacity]
            .into_iter()
            .chain(binding.corners)
        {
            assert!(engine.node_id_by_uuid(uuid).is_some());
        }
    }
    assert_eq!(page.screen.unwrap().surfaces.len(), 128);
    assert!(page.has_more_surfaces);
    assert_eq!(page.surface.unwrap().reference, selected);
    let source = read(&mut engine, request(ScreenEditorKind::Surface, selected.surface.0));
    assert_eq!(source.parameters.len(), 1);
    assert_eq!(source.parameters[0].surface, selected.surface);
    assert!(source.screen.unwrap().surfaces.is_empty());
    assert_eq!(source.surface.unwrap().reference, selected);
    assert_eq!(engine.ui_history_state(), history);
    let media = super::drop_sources::source(&mut engine);
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    let ScreenEditResult::SurfaceChanged { snapshot } = apply(
        &mut engine,
        ScreenEdit::DropSourceAt {
            screen,
            point: Point { x: 0.5, y: 0.5 },
            source: media.media.0,
        },
    ) else {
        panic!()
    };
    assert_eq!(
        snapshot.reference, selected,
        "drop resolves beyond the bounded overlay page"
    );
    assert_eq!(snapshot.definition.source, Some(media));
    assert!(engine.undo().unwrap());
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    assert!(
        !invoke(
            &mut engine,
            ScreenEdit::DropSourceAt {
                screen,
                point: Point { x: f32::NAN, y: 0.5 },
                source: media.media.0
            }
        )
        .success
    );
}

#[test]
fn screen_grid_is_atomic_and_includes_disabled_and_off_page_surfaces() {
    let mut engine = fixture();
    let (screen, first) = create(&mut engine);
    let (_, other) = create(&mut engine);
    let source = super::drop_sources::source(&mut engine);
    for _ in 1..super::super::editor::MAX_EDITOR_SURFACES {
        apply(&mut engine, ScreenEdit::AddSurface { screen, label: None });
    }
    let toggle = |enabled| ScreenEdit::SetScreenGrid { screen, enabled };
    apply(&mut engine, toggle(true));
    let mut authored = definition(&engine, first);
    authored.source = Some(source);
    authored.crop = UnitRect {
        x: 0.125,
        y: 0.25,
        width: 0.5,
        height: 0.5,
    };
    authored.quad.corners[0] = Point { x: 0.125, y: 0.25 };
    authored.opacity = 0.5;
    apply(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: first,
            definition: authored.clone(),
        },
    );
    let ScreenEditResult::SurfaceCreated { reference: off_page } =
        apply(&mut engine, ScreenEdit::AddSurface { screen, label: None })
    else {
        panic!()
    };
    apply(
        &mut engine,
        ScreenEdit::ReorderSurface {
            reference: off_page,
            after: Some(first.surface),
        },
    );
    let disabled = SurfaceDefinition {
        calibration: Calibration::ColorBars,
        enabled: false,
        ..Default::default()
    };
    apply(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: off_page,
            definition: disabled.clone(),
        },
    );
    let query = request(ScreenEditorKind::Screen, screen.0);
    let page = read(&mut engine, query);
    assert!(page.has_more_surfaces);
    assert_eq!(page.all_surfaces_grid, Some(false));
    assert!(
        page.screen
            .unwrap()
            .surfaces
            .iter()
            .all(|surface| { surface.definition.calibration == Calibration::Grid && surface.reference != off_page })
    );

    let before = to_sparse_project_json_pretty(&engine).unwrap();
    let history = engine.undo_len();
    apply(&mut engine, toggle(true));
    assert_eq!(engine.undo_len(), history + 1);
    assert_eq!(read(&mut engine, query).all_surfaces_grid, Some(true));
    assert_eq!(
        definition(&engine, off_page),
        SurfaceDefinition {
            calibration: Calibration::Grid,
            ..disabled.clone()
        }
    );
    apply(&mut engine, toggle(true));
    assert_eq!(engine.undo_len(), history + 1);
    assert!(engine.undo().unwrap());
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    assert!(engine.redo().unwrap());
    assert_eq!(read(&mut engine, query).all_surfaces_grid, Some(true));

    let history = engine.undo_len();
    apply(&mut engine, toggle(false));
    assert_eq!(engine.undo_len(), history + 1);
    assert_eq!(read(&mut engine, query).all_surfaces_grid, Some(false));
    let ScreenEditResult::Manager { snapshot } = apply(&mut engine, ScreenEdit::InspectManager) else {
        panic!()
    };
    let screen_snapshot = snapshot.screens.iter().find(|snapshot| snapshot.id == screen).unwrap();
    assert!(
        screen_snapshot
            .surfaces
            .iter()
            .all(|surface| surface.definition.calibration == Calibration::Off)
    );
    authored.calibration = Calibration::Off;
    assert_eq!(definition(&engine, first), authored);
    assert_eq!(
        definition(&engine, off_page),
        SurfaceDefinition {
            calibration: Calibration::Off,
            ..disabled
        }
    );
    assert_eq!(definition(&engine, other), SurfaceDefinition::default());
    assert!(engine.undo().unwrap());
    assert_eq!(read(&mut engine, query).all_surfaces_grid, Some(true));

    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<crate::app::AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    assert_eq!(read(&mut loaded, query).all_surfaces_grid, Some(true));
    assert_eq!(definition(&loaded, off_page), definition(&engine, off_page));
}

#[test]
fn screen_grid_on_an_empty_screen_does_not_create_history() {
    let mut engine = fixture();
    let (screen, reference) = create(&mut engine);
    apply(&mut engine, ScreenEdit::RemoveSurface { reference });
    let history = engine.ui_history_state();
    let page = read(&mut engine, request(ScreenEditorKind::Screen, screen.0));
    assert!(page.screen.unwrap().surfaces.is_empty());
    assert_eq!(page.all_surfaces_grid, None);
    for enabled in [true, false] {
        apply(&mut engine, ScreenEdit::SetScreenGrid { screen, enabled });
    }
    assert_eq!(engine.ui_history_state(), history);
}
