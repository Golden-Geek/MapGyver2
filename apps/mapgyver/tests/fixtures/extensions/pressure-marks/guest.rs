mod wasm_guest;

use wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v2::{Input, Output};

fn render(samples: Input) -> Output {
    let [width, height, samples @ ..] = samples.as_slice() else {
        return Vec::new();
    };
    let height_ratio = height / width;
    let mut marks = Vec::with_capacity(samples.len());
    for sample in samples.chunks_exact(9) {
        let [x, y, pressure, radius, hardness, red, green, blue, alpha] = <[f64; 9]>::try_from(sample).unwrap();
        let height = radius * (0.25 + 0.75 * pressure);
        let width = (height * height_ratio).clamp(1.0 / 16384.0, 0.25);
        marks.extend([x, y, width, height, hardness, red, green, blue, alpha]);
    }
    marks
}

golden_wasm_guest!(crate::wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v2, render);
