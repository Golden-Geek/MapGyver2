//! A generated, file-free scene independent of any data format.
use std::cell::RefCell;
#[link(wasm_import_module = "scene")]
extern "C" {
    fn input(index: u32) -> f32;
}
thread_local! {static DOTS:RefCell<Vec<[f32;4]>>=const{RefCell::new(Vec::new())};}
#[no_mangle]
pub extern "C" fn update() -> i32 {
    let radius = unsafe { input(24) };
    DOTS.with_borrow_mut(|points| {
        points.clear();
        for index in 0..count() {
            let t = index as f32 / count() as f32;
            let (s, c) = (24. * t).sin_cos();
            points.push([radius * s, 6. * t - 3., radius * c, 0xF89745 as f32 + 1.]);
        }
        points.as_ptr() as i32
    })
}
#[no_mangle]
pub extern "C" fn count() -> u32 {
    4096
}
#[no_mangle]
pub extern "C" fn draft() -> i32 {
    DOTS.with_borrow(|p| p.as_ptr() as i32)
}
#[no_mangle]
pub extern "C" fn draft_count() -> u32 {
    count()
}
