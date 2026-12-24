use super::*;

#[cfg(native_d3d11)]
mod flat_scene;
mod poses;

fn track(start: u64, additive: bool) -> Track {
    Track {
        clip: NodeId(0),
        source: NodeUuid::nil(),
        row: NodeId(0),
        block: Block {
            id: uuid::Uuid::new_v4(),
            start,
            length: 100,
            source_offset: 0,
            fade_in: 0,
            fade_out: 0,
        },
        mode: Mode::Linear,
        reference: None,
        endpoints: [NodeId(1), NodeId(2)],
        additive,
    }
}

fn lens(base: f64, tracks: &[Track], at: u64, from: f64, to: f64) -> Option<ParamValue> {
    let layer = BlockLayer::new(tracks.iter().map(|track| track.block).collect()).unwrap();
    contribute(
        at,
        &ParamValue::Float(base),
        tracks,
        &layer,
        None,
        &mut Vec::new(),
        |track, progress| {
            let (from, to) = if tracks.len() > 1 && !track.additive {
                (30., 30.)
            } else {
                (from, to)
            };
            Ok(mix(Mode::Linear, [from, 0., 0., 0.], [to, 0., 0., 0.], progress))
        },
    )
    .unwrap()
}

#[test]
fn lens_end_is_independent_of_from_and_override_ignores_base() {
    let tracks = [track(100, false)];
    assert_eq!(lens(60., &tracks, 99, 40., 50.), None);
    assert_eq!(lens(60., &tracks, 100, 40., 50.), Some(ParamValue::Float(40.)));
    assert_eq!(lens(60., &tracks, 150, 40., 50.), Some(ParamValue::Float(45.)));
    assert_eq!(lens(60., &tracks, 200, 15., 50.), Some(ParamValue::Float(50.)));
    assert_eq!(lens(90., &tracks, 300, 75., 50.), Some(ParamValue::Float(50.)));
}

#[test]
fn add_uses_the_base_during_overlap_and_after_the_block() {
    let tracks = [track(100, false), track(150, true)];
    assert_eq!(lens(52., &tracks, 175, 8., 8.), Some(ParamValue::Float(45.)));
    assert_eq!(lens(52., &tracks, 200, 8., 8.), Some(ParamValue::Float(60.)));
    assert_eq!(lens(52., &tracks, 250, -20., 8.), Some(ParamValue::Float(60.)));
    assert_eq!(lens(42., &tracks, 250, 20., 8.), Some(ParamValue::Float(50.)));
}
