mod wasm_guest;

use wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v1::{Input, Output};

fn render(samples: Input) -> Output {
    if samples.is_empty() {
        return Vec::new();
    }
    // A valid record followed by an out-of-bounds radius. Both must be withheld.
    vec![
        0.5, 0.5, 0.1, 0.1, 1., 1., 0., 0., 1.,
        0.5, 0.5, 0.5, 0.1, 1., 0., 1., 0., 1.,
    ]
}

golden_wasm_guest!(crate::wasm_guest::feature_mapgyver_dmedia_drender_hcanvas_v1, render);
