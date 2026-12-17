mod wasm_guest;

use wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v1::{Input, Output};

fn render(samples: Input) -> Output {
    let mut marks = Vec::with_capacity(samples.len());
    for sample in samples.chunks_exact(9) {
        let [x, y, pressure, radius, hardness, red, green, blue, alpha] =
            <[f64; 9]>::try_from(sample).unwrap();
        let height = radius * (0.25 + 0.75 * pressure);
        marks.extend([x, y, height * 9.0 / 16.0, height, hardness, red, green, blue, alpha]);
    }
    marks
}

golden_wasm_guest!(crate::wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v1, render);
