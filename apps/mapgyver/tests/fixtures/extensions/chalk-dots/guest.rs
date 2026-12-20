mod wasm_guest;

use wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v2::{Input, Output};

fn shade(input: Input) -> Output {
    let [width, height, dots @ ..] = input.as_slice() else {
        return Vec::new();
    };
    let diameter_scale = width.min(*height);
    let mut marks = Vec::new();
    for dot in dots.chunks_exact(7) {
        let [red, green, blue, alpha, load, down, across] = <[f64; 7]>::try_from(dot).unwrap();
        let radius = diameter_scale * (0.008 + 0.032 * load.clamp(0.0, 1.0));
        marks.extend([
            across,
            down,
            (radius / width).max(1.0 / 16384.0),
            (radius / height).max(1.0 / 16384.0),
            0.9,
            red,
            green,
            blue,
            alpha,
        ]);
    }
    marks
}

golden_wasm_guest!(crate::wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v2, shade);
