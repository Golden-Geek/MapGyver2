use super::*;
use golden_video::image::ImageData;

const WHITE: [f32; 4] = [1.0; 4];

fn effect(unit: Unit, start: f64, end: f64, action: Action) -> Effect {
    Effect {
        unit,
        start,
        end,
        fade: 0.0,
        action,
    }
}

fn render(
    text: &str,
    size: f64,
    effects: &[Effect],
    extent: Extent2D,
    previous: Option<&GlyphCache>,
) -> (Option<Layer>, GlyphCache) {
    let settings = Settings {
        effects: effects.into(),
        ..Default::default()
    };
    layer(text, size, WHITE, &settings, extent, previous).unwrap()
}

fn image(layer: &Layer) -> (&ImageData, UnitRect) {
    let LayerSource::Pattern(Pattern::Canvas(canvas)) = &layer.source else {
        panic!("Text must publish a canvas image");
    };
    (canvas.image().unwrap(), canvas.primitives()[0].bounds())
}

#[test]
fn large_type_rasterizes_full_resolution_edges_from_the_font() {
    let extent = Extent2D::new(7680, 4320).unwrap();
    let (rendered, cache) = render("O", 60.0, &[], extent, None);
    let (image, bounds) = image(rendered.as_ref().unwrap());
    assert!(image.descriptor().extent.height() > 1024);
    assert_eq!(
        image.descriptor().extent.height(),
        (bounds.height * extent.height() as f32).round() as u32
    );
    assert!(
        image
            .pixels()
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .filter(|alpha| (1..=254).contains(alpha))
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 32,
        "outline coverage must retain smooth edges at large sizes"
    );
    let (_, moved) = render(
        "O",
        60.0,
        &[effect(Unit::Character, 0.0, 1.0, Action::Position([0.5, 1.0]))],
        extent,
        Some(&cache),
    );
    assert!(Arc::ptr_eq(&cache.glyphs[&b'O'], &moved.glyphs[&b'O']));
}

#[test]
fn word_and_character_cipher_offsets_compose_and_skip_spaces() {
    let extent = Extent2D::new(640, 360).unwrap();
    let effects = [
        effect(Unit::Word, 0.5, 1.0, Action::CharacterOffset(1)),
        effect(Unit::Character, 0.0, 0.2, Action::CharacterOffset(-2)),
    ];
    let (shifted, _) = render("A Z9z!", 30.0, &effects, extent, None);
    let (expected, _) = render("Y A0a!", 30.0, &[], extent, None);
    let (shifted, bounds) = image(shifted.as_ref().unwrap());
    let (expected, expected_bounds) = image(expected.as_ref().unwrap());
    assert_eq!(bounds, expected_bounds);
    assert_eq!(shifted.pixels(), expected.pixels());
}

#[test]
fn opacity_limits_the_range_and_fades_both_edges() {
    let extent = Extent2D::new(640, 360).unwrap();
    let word = effect(Unit::Word, 0.5, 1.0, Action::Opacity(0.0));
    let (cut, _) = render("HH\nHH", 30.0, std::slice::from_ref(&word), extent, None);
    let (cut, cut_bounds) = image(cut.as_ref().unwrap());
    let word = Effect {
        start: 0.625,
        fade: 1.0,
        ..word
    };
    let (faded, _) = render("HH\nHH", 30.0, &[word], extent, None);
    let (faded, faded_bounds) = image(faded.as_ref().unwrap());
    assert_eq!(cut_bounds.y, faded_bounds.y);
    assert!(faded_bounds.height > cut_bounds.height);
    let row_bytes = faded.descriptor().extent.width() as usize * 4;
    let lower_line = &faded.pixels()[row_bytes * cut.descriptor().extent.height() as usize..];
    assert_eq!(lower_line.iter().skip(3).step_by(4).copied().max(), Some(85));

    let position = |index| UnitPosition { index, count: 4 };
    let effect = Effect {
        start: 0.0,
        fade: 1.0,
        ..effect(Unit::Character, 0.0, 1.0, Action::Opacity(0.0))
    };
    assert_eq!(
        (0..4)
            .map(|index| position(index).influence(&effect).unwrap().0)
            .collect::<Vec<_>>(),
        [0.25, 0.75, 0.75, 0.25]
    );
    assert!(
        position(1)
            .influence(&Effect {
                start: 0.8,
                end: 0.3,
                ..effect
            })
            .is_none()
    );
}

#[test]
fn gradient_and_color_override_follow_effect_order_across_words() {
    use golden_core::{
        node::{Gradient, GradientInterpolation, GradientStop},
        parameter::Color,
    };
    let extent = Extent2D::new(640, 360).unwrap();
    let gradient = Gradient::new(vec![
        GradientStop::new(0.0, Color::new(1.0, 0.0, 0.0, 1.0), GradientInterpolation::Linear),
        GradientStop::new(1.0, Color::new(0.0, 0.0, 1.0, 1.0), GradientInterpolation::Linear),
    ]);
    let gradient = effect(Unit::Word, 0.0, 1.0, Action::Gradient(gradient));
    let green = effect(Unit::Character, 0.25, 0.5, Action::Color([0.0, 1.0, 0.0, 1.0]));
    let colors = |effects: &[Effect]| {
        let (rendered, _) = render("HH HH", 30.0, effects, extent, None);
        let (image, _) = image(rendered.as_ref().unwrap());
        image
            .pixels()
            .chunks_exact(4)
            .filter(|pixel| pixel[3] == 255)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(
        colors(&[gradient.clone(), green.clone()]),
        [[255, 0, 0], [0, 255, 0], [0, 0, 255]].into()
    );
    assert_eq!(colors(&[green, gradient]), [[255, 0, 0], [0, 0, 255]].into());
}

#[test]
fn word_rotation_moves_the_whole_word_around_its_center() {
    let extent = Extent2D::new(640, 360).unwrap();
    let bounds = |unit| {
        let (rendered, _) = render(
            "HHH",
            40.0,
            &[effect(unit, 0.0, 1.0, Action::Rotation(90.0))],
            extent,
            None,
        );
        image(rendered.as_ref().unwrap()).1
    };
    let word = bounds(Unit::Word);
    let character = bounds(Unit::Character);
    assert!(word.width < character.width * 0.5);
    assert!(word.height > character.height * 2.0);
}

#[test]
fn text_anchors_are_independent_and_offsets_use_canvas_pixels() {
    let extent = Extent2D::new(640, 360).unwrap();
    let bounds = |anchor, offset| {
        let settings = Settings {
            placement: Placement { anchor, offset },
            ..Default::default()
        };
        let (rendered, _) = layer("HH", 45.0, WHITE, &settings, extent, None).unwrap();
        image(rendered.as_ref().unwrap()).1
    };
    let center = bounds([0.5, 0.5], [0.0; 2]);
    let left = bounds([0.0, 0.5], [0.0; 2]);
    let bottom = bounds([0.5, 1.0], [0.0; 2]);
    let corner = bounds([1.0, 0.0], [0.0; 2]);
    assert_eq!(left.y, center.y);
    assert_eq!(bottom.x, center.x);
    assert!(left.x < center.x && bottom.y > center.y && corner.x > center.x && corner.y < center.y);
    let moved = bounds([1.0, 0.0], [-30.0, 16.0]);
    assert!(((corner.x - moved.x) * extent.width() as f32 - 30.0).abs() < 0.01);
    assert!(((moved.y - corner.y) * extent.height() as f32 - 16.0).abs() < 0.01);
}

#[test]
fn legacy_text_effects_split_into_normalized_ranges() {
    use golden_core::engine::ProjectNodeRecord;

    let parameter = |decl_id, kind, value| {
        serde_json::json!({
            "uuid": uuid::Uuid::new_v4(),
            "type": kind,
            "meta": { "decl_id": decl_id },
            "data": { "value": value },
        })
    };
    let position = parameter("position_offset", "vec2", serde_json::json!({ "Vec2": [20.0, -4.0] }));
    let uuid = uuid::Uuid::new_v4();
    let children: Vec<ProjectNodeRecord> = serde_json::from_value(serde_json::json!([
        parameter("parameters/text_content", "string", serde_json::json!({ "Str": "TOP\nBOTTOM" })),
        {
            "uuid": uuid::Uuid::new_v4(),
            "type": "mapgyver.media.text_effects",
            "children": [{
                "uuid": uuid,
                "type": "mapgyver.media.text_effect",
                "meta": { "enabled": false },
                "children": [
                    parameter("unit", "enum", serde_json::json!({ "Enum": "Word" })),
                    parameter("index", "int", serde_json::json!({ "Int": 2 })),
                    parameter("trim", "float", serde_json::json!({ "Float": 0.75 })),
                    parameter("trim_fade", "float", serde_json::json!({ "Float": 1.0 })),
                    position.clone(),
                ]
            }]
        }
    ]))
    .unwrap();
    let migrated = migrate_effects(&children);
    assert_eq!(migrated, migrate_effects(&children));
    let effects = &migrated[1].children;
    assert_eq!(effects.len(), 2);
    assert_eq!(effects[0].uuid.0, uuid);
    assert_eq!(effects[0].node_type, super::effects::POSITION);
    assert_eq!(effects[1].node_type, super::effects::OPACITY);
    assert!(effects.iter().all(|effect| effect.meta.enabled == Some(false)));
    let field = |effect: usize, id: &str| {
        effects[effect]
            .children
            .iter()
            .find(|field| field.meta.decl_id.as_ref().unwrap().0 == id)
            .unwrap()
    };
    assert_eq!(
        field(0, "position_offset").uuid.0.to_string(),
        position["uuid"].as_str().unwrap()
    );
    assert_eq!(field(0, "start").data.as_ref().unwrap()["value"]["Float"], 0.5);
    assert_eq!(field(1, "opacity").data.as_ref().unwrap()["value"]["Float"], 0.5);
}
