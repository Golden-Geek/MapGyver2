//! Evaluate ordered mask coverage in Screen output or unwarped Surface source coordinates.
use crate::screens::{
    mask_node::Mask,
    protocol::{MaskOperation, MaskShape, Point},
};
use golden_video::{
    Extent2D,
    plan::UnitRect,
    shader::{FragmentProgram, UniformValue},
};
use std::{
    collections::{HashMap, VecDeque},
    fmt::Write,
};

#[derive(Clone, Debug)]
pub(super) struct MaskPass {
    pub target: golden_video::TextureId,
    pub source: golden_video::TextureId,
    shaders: VecDeque<(String, FragmentProgram)>,
}

impl MaskPass {
    pub(super) fn new(next: &mut u64) -> Result<Self, String> {
        Ok(Self {
            target: super::plan::allocate(next)?,
            source: super::plan::allocate(next)?,
            shaders: VecDeque::new(),
        })
    }

    pub(super) fn program(
        &mut self,
        masks: &[Mask],
        extent: Extent2D,
        viewport: UnitRect,
    ) -> Result<FragmentProgram, String> {
        let (code, uniforms) = source(masks, extent, viewport);
        let cached = self.shaders.iter().position(|(previous, _)| previous == &code);
        let program = if let Some(index) = cached {
            self.shaders.remove(index).unwrap().1
        } else {
            FragmentProgram::compile_glsl(&code).map_err(|error| format!("Mask shader: {error}"))?
        };
        let values = program.with_uniform_values(|field| uniforms.get(&field.name).copied());
        self.shaders.push_front((code, program));
        self.shaders.truncate(4);
        Ok(values)
    }
}

impl PartialEq for MaskPass {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target && self.source == other.source
    }
}
impl Eq for MaskPass {}

fn source(masks: &[Mask], extent: Extent2D, viewport: UnitRect) -> (String, HashMap<String, UniformValue>) {
    // Golden's GLSL adapter exposes up to 64 uniform slots per fragment program.
    const UNIFORMS: usize = 64;
    let mut shader = String::from(
        "float edgeCoverage(float distance, float width) {
            if (width <= 0.0) return step(0.0, distance);
            return smoothstep(-0.5 * width, 0.5 * width, distance);
        }\n",
    );
    let mut uniforms = HashMap::new();
    let parametric = masks.iter().filter(|mask| mask.shape != MaskShape::Bezier).count();
    if parametric < masks.len() {
        shader.push_str(CUBIC_CROSSING);
    }
    let mut path_budget = UNIFORMS.saturating_sub(3 * parametric + masks.len() - parametric);
    for (index, mask) in masks.iter().rev().enumerate() {
        let feather = format!("feather_{index}");
        let feather = if uniforms.len() < UNIFORMS {
            writeln!(shader, "uniform float {feather};").unwrap();
            uniforms.insert(feather.clone(), UniformValue::Float(mask.feather));
            feather
        } else {
            format!("{:?}", mask.feather)
        };
        let coverage = match mask.shape {
            MaskShape::Rectangle | MaskShape::Circle => {
                let [x, y] = axes(mask, extent);
                let mut row = |axis: &str, values: [f32; 4]| {
                    if uniforms.len() < UNIFORMS {
                        let name = format!("mask_{axis}_{index}");
                        writeln!(shader, "uniform vec4 {name};").unwrap();
                        uniforms.insert(name.clone(), UniformValue::Color(values));
                        name
                    } else {
                        let [a, b, c, d] = values;
                        format!("vec4({a:?}, {b:?}, {c:?}, {d:?})")
                    }
                };
                let x = row("x", x);
                let y = row("y", y);
                let distance = if mask.shape == MaskShape::Rectangle {
                    "vec2 edge = (abs(local) - 1.0) * halfSize;
                     return -(length(max(edge, 0.0)) + min(max(edge.x, edge.y), 0.0));"
                } else {
                    // Convert the implicit ellipse distance using its gradient at the contour.
                    "float radius = length(local);
                     float gradient = length(local / halfSize) / max(radius, 1e-6);
                     return (1.0 - radius) / max(gradient, 1e-6);"
                };
                writeln!(
                    shader,
                    "float distance{index}(vec2 p) {{
                    vec2 local = vec2(dot(({x}).xyz, vec3(p, 1.0)), dot(({y}).xyz, vec3(p, 1.0)));
                    vec2 halfSize = vec2(({x}).w, ({y}).w);
                    {distance}
                }}"
                )
                .unwrap();
                format!("edgeCoverage(distance{index}(p), {feather})")
            }
            MaskShape::Bezier => {
                if mask.feather > 0.0 {
                    polygon_path(&mut shader, index, flatten(mask, extent), Some(extent));
                    format!("path{index}(p, {feather})")
                } else {
                    let arches = cubics(mask).flat_map(monotone_y).collect::<Vec<_>>();
                    if 2 * arches.len() < path_budget {
                        let capacity = arches.len().next_multiple_of(4).max(8).min((path_budget - 1) / 2);
                        path_budget -= 2 * capacity + 1;
                        uniform_path(&mut shader, &mut uniforms, index, arches, capacity);
                    } else {
                        polygon_path(&mut shader, index, flatten(mask, extent), None);
                    }
                    format!("(path{index}(p) ? 1.0 : 0.0)")
                }
            }
        };
        let invert = if mask.reverse { "1.0 - " } else { "" };
        writeln!(shader, "float mask{index}(vec2 p) {{ return {invert}{coverage}; }}").unwrap();
    }
    writeln!(
        shader,
        "void main() {{
            vec2 uv = gl_FragCoord.xy / iResolution.xy;
            vec2 p = vec2({:?}, {:?}) + uv * vec2({:?}, {:?});
            float keep = 1.0;",
        viewport.x, viewport.y, viewport.width, viewport.height
    )
    .unwrap();
    for (index, mask) in masks.iter().rev().enumerate() {
        let coverage = format!("mask{index}(p)");
        let expression = match mask.operation {
            MaskOperation::Add if index == 0 => coverage,
            MaskOperation::Add => format!("max(keep, {coverage})"),
            MaskOperation::Subtract => format!("min(keep, 1.0 - {coverage})"),
            MaskOperation::Intersect => format!("min(keep, {coverage})"),
        };
        writeln!(shader, "    keep = {expression};").unwrap();
    }
    // Golden's GLSL texture helper returns straight RGBA and the entry point premultiplies it.
    shader.push_str(
        "    vec4 color = texture(iChannel0, uv);
    fragColor = vec4(color.rgb, color.a * keep);
}\n",
    );
    (shader, uniforms)
}

/// Horizontal ray crossings of a cubic pre-split at its vertical extrema.
const CUBIC_CROSSING: &str = r#"
vec3 cubicCoefficients(vec4 v) {
    vec3 steps = v.yzw - v.xyz;
    return vec3(steps.z - 2.0 * steps.y + steps.x, 3.0 * (steps.y - steps.x), 3.0 * steps.x);
}
float evaluateCubic(vec3 c, float start, float t) {
    return ((c.x * t + c.y) * t + c.z) * t + start;
}
bool cubicCrosses(vec2 p, vec4 x, vec4 y) {
    bool startAbove = y.x > p.y;
    if (startAbove == (y.w > p.y)) return false;
    if (p.x < min(min(x.x, x.y), min(x.z, x.w))) return true;
    if (p.x >= max(max(x.x, x.y), max(x.z, x.w))) return false;
    vec3 c = cubicCoefficients(y);
    float lo = 0.0, hi = 1.0;
    for (int i = 0; i < 22; ++i) {
        float mid = (lo + hi) * 0.5;
        if ((evaluateCubic(c, y.x, mid) > p.y) == startAbove) lo = mid;
        else hi = mid;
    }
    return p.x < evaluateCubic(cubicCoefficients(x), x.x, (lo + hi) * 0.5);
}
"#;

fn uniform_path(
    shader: &mut String,
    uniforms: &mut HashMap<String, UniformValue>,
    index: usize,
    mut arches: Vec<Cubic>,
    capacity: usize,
) {
    let count = format!("path_count_{index}");
    writeln!(shader, "uniform int {count};").unwrap();
    uniforms.insert(count.clone(), UniformValue::Int(arches.len() as i32));
    // Keep shader identity stable when a handle crosses a vertical extremum.
    arches.resize(capacity, arches[0]);
    let mut names = [Vec::new(), Vec::new()];
    for (slot, arch) in arches.into_iter().enumerate() {
        for (axis, values) in [arch.map(|p| p.x), arch.map(|p| p.y)].into_iter().enumerate() {
            let name = format!("cubic_{index}_{slot}_{axis}");
            writeln!(shader, "uniform vec4 {name};").unwrap();
            uniforms.insert(name.clone(), UniformValue::Color(values));
            names[axis].push(name);
        }
    }
    let [x, y] = names.map(|names| names.join(","));
    writeln!(
        shader,
        "bool path{index}(vec2 p) {{
            vec4 x[{capacity}] = vec4[{capacity}]({x});
            vec4 y[{capacity}] = vec4[{capacity}]({y});
            bool inside = false;
            for (int i = 0; i < {count}; ++i) {{
                if (cubicCrosses(p, x[i], y[i])) inside = !inside;
            }}
            return inside;
        }}"
    )
    .unwrap();
}

fn polygon_path(shader: &mut String, index: usize, polygon: Vec<Point>, feather_extent: Option<Extent2D>) {
    let len = polygon.len();
    let bounds = polygon.iter().fold(
        [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        |[left, top, right, bottom], p| [left.min(p.x), top.min(p.y), right.max(p.x), bottom.max(p.y)],
    );
    let [left, top, right, bottom] = bounds;
    let vertices = polygon.into_iter().map(vec2).collect::<Vec<_>>().join(",");
    let (signature, setup, distance, outside, result) = if let Some(extent) = feather_extent {
        let pixels = vec2(Point {
            x: extent.width() as f32,
            y: extent.height() as f32,
        });
        (
            format!("float path{index}(vec2 p, float feather)"),
            format!(
                "const vec2 pixels = {pixels};
                     vec2 margin = (0.5 * feather) / pixels;
                     float nearest = feather * feather;"
            ),
            "vec2 segment = (b - a) * pixels;
             vec2 offset = (p - a) * pixels;
             float t = clamp(dot(offset, segment) / max(dot(segment, segment), 1e-12), 0.0, 1.0);
             vec2 residual = offset - t * segment;
             nearest = min(nearest, dot(residual, residual));",
            "0.0",
            "edgeCoverage((inside ? 1.0 : -1.0) * sqrt(nearest), feather)",
        )
    } else {
        (
            format!("bool path{index}(vec2 p)"),
            "const vec2 margin = vec2(0.0);".into(),
            "",
            "false",
            "inside",
        )
    };
    writeln!(
        shader,
        "{signature} {{
            {setup}
            if (any(lessThan(p, vec2({left:?}, {top:?}) - margin)) || any(greaterThan(p, vec2({right:?}, {bottom:?}) + margin))) return {outside};
            const vec2 points[{len}] = vec2[{len}]({vertices});
            bool inside = false;
            vec2 a = points[{len} - 1];
            for (int i = 0; i < {len}; ++i) {{
                vec2 b = points[i];
                if ((a.y > p.y) != (b.y > p.y)) {{
                    float x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                    if (p.x < x) inside = !inside;
                }}
                {distance}
                a = b;
            }}
            return {result};
        }}"
    )
    .unwrap();
}

/// Rotated shape coordinates and the pixel half-size along each local axis.
fn axes(mask: &Mask, extent: Extent2D) -> [[f32; 4]; 2] {
    let short = extent.width().min(extent.height()) as f32;
    let aspect = [extent.width() as f32 / short, extent.height() as f32 / short];
    let half = if mask.shape == MaskShape::Rectangle {
        [mask.size.x * aspect[0] * 0.5, mask.size.y * aspect[1] * 0.5]
    } else {
        [mask.radius * mask.ellipse_scale.x, mask.radius * mask.ellipse_scale.y]
    };
    let (sin, cos) = mask.rotation.to_radians().sin_cos();
    let rows = [[cos, sin], [-sin, cos]];
    std::array::from_fn(|axis| {
        let [x, y] = rows[axis];
        let x = x * aspect[0] / half[axis];
        let y = y * aspect[1] / half[axis];
        [x, y, -x * mask.center.x - y * mask.center.y, half[axis] * short]
    })
}

fn vec2(point: Point) -> String {
    format!("vec2({:?}, {:?})", point.x, point.y)
}

type Cubic = [Point; 4];

fn cubics(mask: &Mask) -> impl Iterator<Item = Cubic> + '_ {
    mask.points.iter().enumerate().map(|(index, a)| {
        let b = &mask.points[(index + 1) % mask.points.len()];
        let p = a.anchor;
        let q = b.anchor;
        [
            p,
            Point {
                x: p.x + a.outgoing.x,
                y: p.y + a.outgoing.y,
            },
            Point {
                x: q.x + b.incoming.x,
                y: q.y + b.incoming.y,
            },
            q,
        ]
    })
}

fn monotone_y(control: Cubic) -> impl Iterator<Item = Cubic> {
    let [p, q, r, s] = control.map(|p| f64::from(p.y));
    let [d0, d1, d2] = [q - p, r - q, s - r];
    let a = d0 - 2.0 * d1 + d2;
    let b = 2.0 * (d1 - d0);
    let discriminant = b * b - 4.0 * a * d0;
    let mut extrema = if a == 0.0 {
        [-d0 / b, f64::NAN]
    } else if discriminant > 0.0 {
        // Compute both roots without cancelling the small one.
        let q = -0.5 * (b + discriminant.sqrt().copysign(b));
        [q / a, d0 / q]
    } else {
        [f64::NAN; 2]
    };
    extrema.sort_by(f64::total_cmp);
    let mut tail = control;
    let mut start = 0.0;
    let mut left = [None; 2];
    for (i, t) in extrema.into_iter().enumerate() {
        if t > start && t < 1.0 {
            let (part, remainder) = split(tail, ((t - start) / (1.0 - start)) as f32);
            left[i] = Some(part);
            tail = remainder;
            start = t;
        }
    }
    left.into_iter().flatten().chain([tail])
}

fn flatten(mask: &Mask, extent: Extent2D) -> Vec<Point> {
    let scale = [extent.width() as f32, extent.height() as f32];
    let mut polygon = Vec::new();
    for control in cubics(mask) {
        let mut pending = VecDeque::from([(control, 0)]);
        while let Some(([a, b, c, d], depth)) = pending.pop_front() {
            if depth == 6 || (flatness(a, d, b, scale) <= 0.25 && flatness(a, d, c, scale) <= 0.25) {
                polygon.push(a);
            } else {
                let (left, right) = split([a, b, c, d], 0.5);
                pending.push_front((right, depth + 1));
                pending.push_front((left, depth + 1));
            }
        }
    }
    polygon
}

fn flatness(a: Point, b: Point, p: Point, scale: [f32; 2]) -> f32 {
    let x = (b.x - a.x) * scale[0];
    let y = (b.y - a.y) * scale[1];
    let u = (p.x - a.x) * scale[0];
    let v = (p.y - a.y) * scale[1];
    let span = x * x + y * y;
    let t = if span == 0.0 {
        0.0
    } else {
        ((u * x + v * y) / span).clamp(0.0, 1.0)
    };
    (u - t * x).hypot(v - t * y)
}

fn split([a, b, c, d]: Cubic, t: f32) -> (Cubic, Cubic) {
    let mix = |a: Point, b: Point| Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    };
    let ab = mix(a, b);
    let bc = mix(b, c);
    let cd = mix(c, d);
    let left = mix(ab, bc);
    let right = mix(bc, cd);
    let position = mix(left, right);
    ([a, ab, left, position], [position, right, cd, d])
}
