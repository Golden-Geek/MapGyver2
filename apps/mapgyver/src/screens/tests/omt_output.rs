use super::*;
use golden_core::app::{from_sparse_project_json, to_sparse_project_json_pretty, validate_engine_project_candidate};
use golden_video::Extent2D;

#[test]
fn omt_screen_is_typed_and_names_are_unique_within_omt() {
    let mut engine = fixture();
    let (screen, _) = create(&mut engine);
    let (other, _) = create(&mut engine);
    let extent = Extent2D::new(320, 240).unwrap();
    let configure = |screen, sender: Option<&str>, extent| ScreenEdit::ConfigureScreen {
        screen,
        definition: ScreenDefinition {
            target: Some(ScreenTarget::Omt {
                sender: sender.map(str::to_owned),
                extent,
            }),
            frame_rate: ScreenFrameRate::Explicit { fps: 24.0 },
            ..Default::default()
        },
    };

    let inspect = |engine: &AppEngine| {
        super::super::inspect(engine)
            .unwrap()
            .screens
            .into_iter()
            .find(|row| row.id == screen)
            .unwrap()
            .definition
    };
    apply(&mut engine, configure(screen, None, extent));
    assert_eq!(
        inspect(&engine).target.unwrap().sender_name("Stage (A)").unwrap(),
        "MapGyver - Stage _A_"
    );
    assert!(!invoke(&mut engine, configure(screen, Some("Bad (name)"), extent)).success);
    assert!(!invoke(&mut engine, configure(screen, None, Extent2D::new(15, 120).unwrap())).success);

    apply(&mut engine, configure(screen, Some("Stage A"), extent));
    assert!(!invoke(&mut engine, configure(other, Some("stage a"), extent)).success);
    apply(
        &mut engine,
        ScreenEdit::ConfigureScreen {
            screen: other,
            definition: ScreenDefinition {
                target: Some(ScreenTarget::Ndi {
                    sender: Some("Stage A".into()),
                    extent,
                }),
                ..Default::default()
            },
        },
    );
    let expected = inspect(&engine);
    assert!(engine.undo().unwrap());
    assert!(engine.undo().unwrap());
    assert_ne!(inspect(&engine), expected);
    assert!(engine.redo().unwrap());
    assert_eq!(inspect(&engine), expected);

    let json = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reloaded = from_sparse_project_json(&json).unwrap();
    reloaded.apply_edits().unwrap();
    validate_engine_project_candidate(&reloaded).unwrap();
    assert_eq!(inspect(&reloaded), expected);
}
