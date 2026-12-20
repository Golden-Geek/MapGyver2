//! Potree 2 DEFAULT decoder for MapGyver's streaming scene ABI.
mod columns;
mod import;
mod lod;
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{BinaryHeap, HashMap, VecDeque},
};
type Point = [f32; 4];
type V = [f32; 3];
type Result<T> = std::result::Result<T, &'static str>;
#[link(wasm_import_module = "scene")]
extern "C" {
    fn read(file: u32, offset: u64, dst: *mut u8, len: usize) -> i32;
    fn seconds() -> f32;
    fn input(i: u32) -> f32;
    fn report(ptr: *const u8, len: usize);
}
fn status(s: &str) {
    unsafe { report(s.as_ptr(), s.len()) }
}
fn bytes(file: u32, offset: u64, len: usize) -> Result<Vec<u8>> {
    if len > 64 << 20 {
        return Err("Oversized point block");
    }
    let mut buf = vec![0; len];
    let n = unsafe { read(file, offset, buf.as_mut_ptr(), len) };
    if n < 0 || file != 0 && n as usize != len {
        return Err("Incomplete point data or read limit reached");
    }
    buf.truncate(n as usize);
    Ok(buf)
}
fn u64le(b: &[u8]) -> u64 {
    u64::from_le_bytes(b[..8].try_into().unwrap())
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn u16le(b: &[u8]) -> u32 {
    u16::from_le_bytes(b[..2].try_into().unwrap()) as u32
}
fn vec3(v: &Value) -> Result<[f64; 3]> {
    serde_json::from_value(v.clone()).map_err(|_| "Invalid coordinate bounds")
}
#[derive(Default)]
struct Cell {
    center: V,
    side: f32,
    depth: u8,
    children: Vec<usize>,
    proxy: Option<(u64, usize)>,
    offset: u64,
    count: usize,
}
struct Cloud {
    nodes: Vec<Cell>,
    spacing: f32,
    total: u64,
    scale: V,
    offset: V,
    stride: usize,
    position: usize,
    rgb: Option<(usize, u32)>,
    intensity: Option<usize>,
    class: Option<usize>,
    cache: HashMap<usize, Vec<Point>>,
    cached: usize,
    mode: u32,
    selection: Vec<(usize, usize)>,
    draft: Vec<Point>,
    points: Vec<Point>,
    births: Vec<f32>,
    height: f32,
}
impl Cloud {
    fn open() -> Result<Self> {
        let raw = bytes(0, 0, 1 << 20)?;
        let m: Value = serde_json::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw))
            .map_err(|_| "Choose Potree 2 metadata.json")?;
        if m["version"] != "2.0" || m["encoding"] != "DEFAULT" {
            return Err("Expected Potree 2 DEFAULT encoding");
        }
        let attrs = m["attributes"].as_array().ok_or("Missing attributes")?;
        let mut stride = 0;
        let mut fields = HashMap::new();
        for a in attrs {
            let size = a["size"]
                .as_u64()
                .filter(|s| (1..=1024).contains(s))
                .ok_or("Invalid attribute size")? as usize;
            fields.insert(
                a["name"].as_str().ok_or("Missing attribute name")?.to_lowercase(),
                (stride, size, a),
            );
            stride += size;
        }
        let &(position, 12, pos) = fields.get("position").ok_or("Missing position")? else {
            return Err("Expected int32 XYZ");
        };
        if pos["type"] != "int32" {
            return Err("Expected int32 XYZ");
        }
        let lo = vec3(&pos["min"])?;
        let hi = vec3(&pos["max"])?;
        let offset = vec3(&m["offset"])?;
        let scale = vec3(&m["scale"])?;
        let min = vec3(&m["boundingBox"]["min"])?;
        let max = vec3(&m["boundingBox"]["max"])?;
        // Cancel the geospatial offset in double precision. Keep native units.
        let center = |i: usize| (hi[i] + lo[i]) * 0.5;
        let side = (0..3).map(|i| max[i] - min[i]).fold(0., f64::max);
        let root = Cell {
            center: std::array::from_fn(|i| ((min[i] - center(i)) + side * 0.5) as f32),
            side: side as f32,
            proxy: Some((
                0,
                m["hierarchy"]["firstChunkSize"].as_u64().ok_or("Invalid hierarchy")? as usize,
            )),
            ..Default::default()
        };
        let rgb = fields.get("rgb").filter(|(_, s, _)| *s == 6).map(|(i, _, a)| {
            (
                *i,
                if (0..3).any(|c| a["max"][c].as_f64().unwrap_or(65535.) > 255.) {
                    8
                } else {
                    0
                },
            )
        });
        let field = |k: &str, n: usize| fields.get(k).filter(|(_, s, _)| *s == n).map(|t| t.0);
        Ok(Self {
            nodes: vec![root],
            spacing: (m["spacing"].as_f64().ok_or("Missing spacing")?) as f32,
            total: m["points"].as_u64().unwrap_or_default(),
            scale: scale.map(|v| (v) as f32),
            offset: std::array::from_fn(|i| (offset[i] - center(i)) as f32),
            stride,
            position,
            rgb,
            intensity: field("intensity", 2),
            class: field("classification", 1),
            cache: HashMap::new(),
            cached: 0,
            mode: 0,
            selection: vec![],
            draft: vec![],
            points: vec![],
            births: vec![],
            height: (hi[1] - lo[1]).max(1e-6) as f32,
        })
    }
    fn expand(&mut self, root: usize) -> Result<()> {
        let Some((offset, len)) = self.nodes[root].proxy.take() else {
            return Ok(());
        };
        if len == 0 || len % 22 != 0 {
            return Err("Invalid hierarchy chunk");
        }
        let mut todo = VecDeque::from([root]);
        for r in bytes(1, offset, len)?.chunks_exact(22) {
            let idx = todo.pop_front().ok_or("Unexpected hierarchy record")?;
            let offset = u64le(&r[6..]);
            let size = u64le(&r[14..]);
            let count = u32le(&r[2..]) as usize;
            if r[0] == 2 && idx != root {
                self.nodes[idx].proxy = Some((offset, size as usize));
                continue;
            }
            if r[0] > 1 || self.nodes[idx].depth > 32 || size != count as u64 * self.stride as u64 || size > 64 << 20 {
                return Err("Invalid or oversized hierarchy record");
            }
            self.nodes[idx].offset = offset;
            self.nodes[idx].count = count;
            for child in 0..8 {
                if r[1] & (1 << child) == 0 {
                    continue;
                }
                let id = self.nodes.len();
                if id >= 1_000_000 {
                    return Err("Hierarchy limit exceeded");
                }
                let n = &self.nodes[idx];
                let side = n.side * 0.5;
                let center =
                    std::array::from_fn(|i| n.center[i] + if child & (4 >> i) == 0 { -side * 0.5 } else { side * 0.5 });
                self.nodes.push(Cell {
                    center,
                    side,
                    depth: n.depth + 1,
                    ..Default::default()
                });
                self.nodes[idx].children.push(id);
                todo.push_back(id);
            }
        }
        if !todo.is_empty() {
            return Err("Truncated hierarchy");
        }
        Ok(())
    }
    fn load(&mut self, id: usize) -> Result<()> {
        if self.cache.contains_key(&id) {
            return Ok(());
        }
        let n = &self.nodes[id];
        let raw = bytes(2, n.offset, n.count * self.stride)?;
        let mut pts = Vec::with_capacity(n.count);
        for r in raw.chunks_exact(self.stride) {
            let [x, y, z]: V = std::array::from_fn(|i| {
                u32le(&r[self.position + i * 4..]) as i32 as f32 * self.scale[i] + self.offset[i]
            });
            let rgb = match self.mode {
                1 => {
                    let h = ((y / self.height + 0.5) * 255.).clamp(0., 255.) as u32;
                    h + ((255u32.saturating_sub(h.abs_diff(128) * 2)) << 8) + ((255 - h) << 16)
                }
                2 => self
                    .intensity
                    .map_or(0xffffff, |i| ((u16le(&r[i..]) as f32).sqrt() as u32) * 0x10101),
                3 => self.class.map_or(0xffffff, |i| (r[i] as u32 * 0x985e37) & 0xffffff),
                4 => 0xffffff,
                _ => self.rgb.map_or(0xffffff, |(i, shift)| {
                    let c = |j| (u16le(&r[i + j..]) >> shift).min(255);
                    c(0) | (c(2) << 8) | (c(4) << 16)
                }),
            };
            pts.push([x, y, z, (rgb + 1) as f32]);
        }
        // Stable prefixes remain spatially representative even for files
        // whose records were written in Morton or acquisition order.
        let mut seed = (n.offset as u32) ^ 0xa5f1523d;
        for i in (1..pts.len()).rev() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let j = ((seed as u64 * (i + 1) as u64) >> 32) as usize;
            pts.swap(i, j);
        }
        self.cached += pts.len();
        self.cache.insert(id, pts);
        Ok(())
    }
    fn overview(&mut self) -> Result<()> {
        let mut layer = vec![0];
        let mut ids = vec![];
        let mut total = 0;
        while !layer.is_empty() && total < 131072 {
            let mut next = vec![];
            for id in layer {
                self.expand(id)?;
                let n = &self.nodes[id];
                if n.count > 0 {
                    ids.push(id);
                    total += n.count;
                }
                next.extend_from_slice(&n.children);
            }
            layer = next;
        }
        // Stratify the combined overview over all blocks, then shuffle once.
        // Every smaller GPU preview budget gets an even sample of the site.
        let target = total.min(131072);
        let mut acc = 0;
        for id in ids {
            self.load(id)?;
            for point in &self.cache[&id] {
                acc += target;
                if acc >= total {
                    acc -= total;
                    self.draft.push(*point);
                }
            }
        }
        let mut seed = 0x672c341u32;
        for i in (1..self.draft.len()).rev() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            self.draft.swap(i, ((seed as u64 * (i + 1) as u64) >> 32) as usize);
        }
        Ok(())
    }
    fn render(&mut self) -> Result<i32> {
        let a: [f32; 28] = std::array::from_fn(|i| unsafe { input(i as u32) });
        let mode = a[26] as u32;
        if mode != self.mode {
            self.mode = mode;
            self.cache.clear();
            self.selection.clear();
            self.cached = 0;
        }
        if self.draft.is_empty() {
            self.overview()?;
        }
        let selected = self.select(&a)?;
        if selected == self.selection && !self.points.is_empty() {
            return Ok(-1);
        }
        self.points.clear();
        let mut offsets = HashMap::new();
        let mut start = 0;
        for &(id, count) in &self.selection {
            offsets.insert(id, (start, count));
            start += count;
        }
        let mut births = Vec::with_capacity(selected.iter().map(|x| x.1).sum());

        if self.cached > 4_000_000 {
            self.cache
                .retain(|id, _| selected.binary_search_by_key(id, |s| s.0).is_ok());
            self.cached = self.cache.values().map(Vec::len).sum();
        }
        for &(id, count) in &selected {
            self.load(id)?;
            self.points.extend_from_slice(&self.cache[&id][..count]);
        }
        let now = unsafe { seconds() };
        for &(id, count) in &selected {
            let (start, old) = offsets.get(&id).copied().unwrap_or_default();
            let kept = old.min(count);
            births.extend_from_slice(&self.births[start..start + kept]);
            births.resize(births.len() + count - kept, now);
        }
        self.births = births;
        self.selection = selected;
        status(&format!(
            "{} points · {} visible blocks",
            self.total,
            self.selection.len()
        ));
        Ok(self.points.as_ptr() as i32)
    }
}
thread_local! {static CLOUD:RefCell<Option<Cloud>>=const{RefCell::new(None)};}
#[no_mangle]
pub extern "C" fn update() -> i32 {
    let result = CLOUD.with_borrow_mut(|state| {
        if state.is_none() {
            *state = Some(Cloud::open()?)
        }
        state.as_mut().unwrap().render()
    });
    result.unwrap_or_else(|e| {
        status(e);
        -2
    })
}
#[no_mangle]
pub extern "C" fn count() -> usize {
    CLOUD.with_borrow(|s| s.as_ref().unwrap().points.len())
}
#[no_mangle]
pub extern "C" fn draft_count() -> usize {
    CLOUD.with_borrow(|s| s.as_ref().unwrap().draft.len())
}
#[no_mangle]
pub extern "C" fn draft() -> *const Point {
    CLOUD.with_borrow(|s| s.as_ref().unwrap().draft.as_ptr())
}

#[no_mangle]
pub extern "C" fn birth() -> *const f32 {
    CLOUD.with_borrow(|s| s.as_ref().unwrap().births.as_ptr())
}
