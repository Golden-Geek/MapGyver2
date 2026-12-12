//! Decode typed extension records on capture and lower bounded brush geometry on the plan worker.
use std::sync::{Arc, Mutex};

use golden_core::{
    extensions::NodeField,
    node::{Node, NodeId},
    parameter::ParamValue,
};
use golden_video::{
    Extent2D, LinearColor, Opacity,
    plan::{
        BlendMode, CanvasPaint, CanvasPattern, CanvasPrimitive, Layer, LayerSource, MAX_CANVAS_PRIMITIVES, Pattern,
        Point, ProjectiveMapping, Quad, SampleFilter, UnitRect,
    },
};
use serde::Deserialize;

use crate::{app::AppEngine, media::sequence::animation::Samples};

const MAX_STROKES: usize = 512;
const MAX_STROKE_SAMPLES: usize = 1024;
const MAX_SAMPLES: usize = 32_768;
pub(crate) const MAX_DRAWING_DABS: usize = 8192;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    collection: String,
    radius: String,
    color: String,
    wetness: String,
    samples: String,
    point: String,
}

impl Layout {
    pub(super) fn validate(&self, fields: &[NodeField]) -> Result<(), String> {
        let Some(NodeField::Collection { fields, max_rows, .. }) = super::field(fields, &self.collection) else {
            return Err("canvasStrokes requires a stroke collection".into());
        };
        if usize::from(*max_rows) > MAX_STROKES {
            return Err(format!("canvasStrokes admits at most {MAX_STROKES} strokes"));
        }
        let param = |fields, path| match super::field(fields, path) {
            Some(NodeField::Parameter { default, .. }) => Some(default),
            _ => None,
        };
        if !matches!(param(fields, &self.radius), Some(ParamValue::Float(_)))
            || !matches!(param(fields, &self.wetness), Some(ParamValue::Float(_)))
            || !matches!(param(fields, &self.color), Some(ParamValue::Color(..)))
        {
            return Err("canvasStrokes requires Float radius, Float wetness and Color fields on each stroke".into());
        }
        let Some(NodeField::Collection { fields, max_rows, .. }) = super::field(fields, &self.samples) else {
            return Err("canvasStrokes requires an ordered sample collection on each stroke".into());
        };
        if usize::from(*max_rows) > MAX_STROKE_SAMPLES
            || !matches!(param(fields, &self.point), Some(ParamValue::Vec3(..)))
        {
            return Err(format!(
                "canvasStrokes requires at most {MAX_STROKE_SAMPLES} Vec3 pressure samples per stroke"
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::media) struct Cache {
    scene: Mutex<Option<(u64, Option<Arc<Scene>>)>>,
}

impl Cache {
    pub(super) fn capture(
        &self,
        revision: u64,
        engine: &AppEngine,
        layout: &Layout,
        owner: NodeId,
        sampled: &Samples,
    ) -> Option<Arc<Scene>> {
        if !sampled.is_empty() {
            return Scene::capture(engine, layout, owner, sampled).map(Arc::new);
        }
        let mut scene = self.scene.lock().ok()?;
        if let Some((cached_revision, cached)) = &*scene
            && *cached_revision == revision
        {
            return cached.clone();
        }
        let captured = Scene::capture(engine, layout, owner, sampled).map(Arc::new);
        *scene = Some((revision, captured.clone()));
        captured
    }
}

pub(in crate::media) struct Scene {
    strokes: Vec<Stroke>,
    compiled: Mutex<Option<Compiled>>,
}
struct Compiled {
    extent: Extent2D,
    layers: Option<Arc<[Layer]>>,
}
struct Stroke {
    radius: f32,
    color: [f32; 4],
    wetness: f32,
    points: Vec<[f32; 3]>,
}

impl Scene {
    fn capture(engine: &AppEngine, layout: &Layout, owner: NodeId, sampled: &Samples) -> Option<Self> {
        let strokes = super::child_path(engine, owner, &layout.collection)?;
        let mut scene = Self {
            strokes: Vec::new(),
            compiled: Mutex::default(),
        };
        let mut remaining = MAX_SAMPLES;
        for stroke in children(engine, strokes) {
            if scene.strokes.len() == MAX_STROKES {
                return None;
            }
            let value = |field| super::value(engine, stroke, field, sampled);
            let ParamValue::Float(radius) = value(&layout.radius)? else {
                return None;
            };
            let ParamValue::Float(wetness) = value(&layout.wetness)? else {
                return None;
            };
            let ParamValue::Color(r, g, b, a) = value(&layout.color)? else {
                return None;
            };
            let samples = super::child_path(engine, stroke, &layout.samples)?;
            let mut points = Vec::new();
            for point in children(engine, samples) {
                if remaining == 0 || points.len() == MAX_STROKE_SAMPLES {
                    return None;
                }
                let ParamValue::Vec3(x, y, pressure) = super::value(engine, point, &layout.point, sampled)? else {
                    return None;
                };
                points.push([unit(*x)?, unit(*y)?, unit(*pressure)?]);
                remaining -= 1;
            }
            scene.strokes.push(Stroke {
                radius: unit(*radius)?.clamp(0.001, 0.2),
                color: [unit(*r)?, unit(*g)?, unit(*b)?, unit(*a)?],
                wetness: unit(*wetness)?,
                points,
            });
        }
        Some(scene)
    }

    pub(in crate::media) fn layers(&self, extent: Extent2D) -> Option<Arc<[Layer]>> {
        let mut compiled = self.compiled.lock().ok()?;
        if let Some(cached) = &*compiled
            && cached.extent == extent
        {
            return cached.layers.clone();
        }
        let layers = self.compile(extent);
        *compiled = Some(Compiled {
            extent,
            layers: layers.clone(),
        });
        layers
    }

    fn compile(&self, extent: Extent2D) -> Option<Arc<[Layer]>> {
        let short = extent.width().min(extent.height()) as f32;
        let axes = [short / extent.width() as f32, short / extent.height() as f32];
        let mut dabs = Vec::new();
        for stroke in &self.strokes {
            stroke.interpolate(axes, short, &mut dabs)?;
        }
        dabs.chunks(MAX_CANVAS_PRIMITIVES)
            .map(compile_batch)
            .collect::<Option<Arc<[_]>>>()
    }
}

fn children(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let first = engine.nodes.get(parent).and_then(|node| node.node_data().first_child);
    std::iter::successors(first, |id| {
        engine.nodes.get(*id).and_then(|node| node.node_data().next_sibling)
    })
}

fn unit(value: f64) -> Option<f32> {
    value.is_finite().then(|| value.clamp(0.0, 1.0) as f32)
}

struct Dab {
    // Target-normalized left, top, right, bottom. May extend beyond the target.
    edges: [f32; 4],
    hardness: Opacity,
    paint: CanvasPaint,
}

impl Stroke {
    fn interpolate(&self, axes: [f32; 2], short: f32, dabs: &mut Vec<Dab>) -> Option<()> {
        let Some((first, _)) = self.points.split_first() else {
            return Some(());
        };
        if self.color[3] == 0.0 {
            return Some(());
        }
        let hardness = Opacity::new(0.86 - self.wetness * 0.56).ok()?;
        let spacing = (self.radius * 0.20).max(0.45 / short);
        self.dab(*first, axes, hardness, dabs)?;
        for points in self.points.windows(2) {
            let from = points[0];
            let to = points[1];
            let distance = ((to[0] - from[0]) / axes[0]).hypot((to[1] - from[1]) / axes[1]);
            if distance == 0.0 {
                if to[2] > from[2] {
                    self.dab(to, axes, hardness, dabs)?;
                }
                continue;
            }
            let steps = (distance / spacing).ceil() as usize;
            if steps > MAX_DRAWING_DABS - dabs.len() {
                return None;
            }
            for index in 1..=steps {
                let t = index as f32 / steps as f32;
                let point = std::array::from_fn(|axis| (to[axis] - from[axis]).mul_add(t, from[axis]));
                self.dab(point, axes, hardness, dabs)?;
            }
        }
        Some(())
    }

    fn dab(&self, [x, y, pressure]: [f32; 3], axes: [f32; 2], hardness: Opacity, dabs: &mut Vec<Dab>) -> Option<()> {
        if dabs.len() >= MAX_DRAWING_DABS {
            return None;
        }
        let radius = self.radius * (0.25 + 0.75 * pressure) * (0.8 + 0.2 * self.wetness);
        let [rx, ry] = axes.map(|axis| radius * axis);
        let [r, g, b, alpha] = self.color;
        let opacity = alpha * (0.10 + 0.72 * self.wetness) * (0.4 + 0.6 * pressure);
        let color = LinearColor::from_straight(r, g, b, opacity).ok()?;
        dabs.push(Dab {
            edges: [x - rx, y - ry, x + rx, y + ry],
            hardness,
            paint: CanvasPaint::solid(color),
        });
        Some(())
    }
}

/// Map each packet to just the region it paints; the shared compositor clips off-canvas marks.
fn compile_batch(dabs: &[Dab]) -> Option<Layer> {
    let [left, top, right, bottom] = dabs.iter().fold(
        [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        |bounds, dab| {
            [
                bounds[0].min(dab.edges[0]),
                bounds[1].min(dab.edges[1]),
                bounds[2].max(dab.edges[2]),
                bounds[3].max(dab.edges[3]),
            ]
        },
    );
    let width = (right - left).max(0.0002);
    let height = (bottom - top).max(0.0002);
    let uv_x = |x: f32| ((x - left) / width).clamp(0.0, 1.0);
    let uv_y = |y: f32| ((y - top) / height).clamp(0.0, 1.0);
    let primitives = dabs
        .iter()
        .map(|dab| {
            let [x0, y0, x1, y1] = dab.edges;
            let [x, y] = [uv_x(x0), uv_y(y0)];
            CanvasPrimitive::brush_dab(
                UnitRect {
                    x,
                    y,
                    width: uv_x(x1) - x,
                    height: uv_y(y1) - y,
                },
                dab.hardness,
                dab.paint,
            )
        })
        .collect::<Option<Vec<_>>>()?;
    let quad = Quad {
        corners: [
            Point { x: left, y: top },
            Point {
                x: left + width,
                y: top,
            },
            Point {
                x: left + width,
                y: top + height,
            },
            Point {
                x: left,
                y: top + height,
            },
        ],
    };
    Some(Layer {
        source: LayerSource::Pattern(Pattern::Canvas(CanvasPattern::new(primitives)?)),
        opacity: Opacity::OPAQUE,
        opacity_envelope: None,
        blend: BlendMode::Normal,
        filter: SampleFilter::Linear,
        mapping: Some(ProjectiveMapping::new(UnitRect::FULL, quad).ok()?),
    })
}
