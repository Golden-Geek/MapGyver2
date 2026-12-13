//! Project package-authored node data into a bounded operation and render its primitive list.
use std::sync::{Arc, Mutex};

use golden_core::{
    extensions::{ExtensionPackage, NodeField},
    node::NodeId,
    parameter::ParamValue,
};
use golden_extension_runtime::{CompiledOperation, MAX_OPERATION_BYTES};
use golden_video::{
    Extent2D, LinearColor, Opacity,
    plan::{
        BlendMode, CanvasPaint, CanvasPattern, CanvasPrimitive, Layer, LayerSource, MAX_CANVAS_PRIMITIVES, Pattern,
        Point, ProjectiveMapping, Quad, SampleFilter, UnitRect,
    },
};
use serde::Deserialize;

use crate::{app::AppEngine, media::sequence::animation::Samples};

use super::{child_path, children, field, value};

pub(crate) const MAX_CANVAS_COMMANDS: usize = 8192;
const COMMAND_BYTES: usize = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    operation: String,
    input: Projection,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    #[serde(default)]
    fields: Vec<String>,
    #[serde(default)]
    collections: Vec<Collection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Collection {
    path: String,
    projection: Projection,
}

impl Layout {
    pub(super) fn prepare(
        &self,
        package: &ExtensionPackage,
        fields: &[NodeField],
    ) -> Result<CompiledOperation, String> {
        self.input.validate(fields)?;
        let operation = package
            .manifest()
            .operations
            .iter()
            .find(|op| op.id == self.operation)
            .ok_or("canvas requires a package operation")?;
        let source = package
            .asset(&operation.module)
            .ok_or("canvas operation module is missing")?;
        CompiledOperation::prepare(source, &operation.entry).map_err(|error| error.to_string())
    }
}

impl Projection {
    fn validate(&self, schema: &[NodeField]) -> Result<(), String> {
        for path in &self.fields {
            if !matches!(field(schema, path), Some(NodeField::Parameter { default, .. }) if packet_value(default).is_some())
            {
                return Err(format!("invalid canvas input field {path}"));
            }
        }
        for collection in &self.collections {
            let Some(NodeField::Collection { fields, .. }) = field(schema, &collection.path) else {
                return Err(format!("invalid canvas collection {}", collection.path));
            };
            collection.projection.validate(fields)?;
        }
        Ok(())
    }

    fn capture(&self, engine: &AppEngine, parent: NodeId, samples: &Samples, packet: &mut Vec<u8>) -> Option<()> {
        for path in &self.fields {
            for word in packet_value(value(engine, parent, path, samples)?)?
                .into_iter()
                .flatten()
            {
                extend(packet, &word)?;
            }
        }
        for collection in &self.collections {
            let folder = child_path(engine, parent, &collection.path)?;
            let count = u32::try_from(children(engine, folder).count()).ok()?;
            extend(packet, &count.to_le_bytes())?;
            for row in children(engine, folder) {
                collection.projection.capture(engine, row, samples, packet)?;
            }
        }
        Some(())
    }
}

fn extend(packet: &mut Vec<u8>, word: &[u8; 4]) -> Option<()> {
    (packet.len() <= MAX_OPERATION_BYTES - 4).then(|| packet.extend_from_slice(word))
}

fn packet_value(value: &ParamValue) -> Option<[Option<[u8; 4]>; 4]> {
    let floats = |values: [Option<f64>; 4]| values.map(|slot| slot.map(|number| (number as f32).to_le_bytes()));
    Some(match value {
        ParamValue::Float(a) => floats([Some(*a), None, None, None]),
        ParamValue::Int(value) => [Some(i32::try_from(*value).ok()?.to_le_bytes()), None, None, None],
        ParamValue::Bool(value) => [Some(u32::from(*value).to_le_bytes()), None, None, None],
        ParamValue::Vec2(a, b) => floats([Some(*a), Some(*b), None, None]),
        ParamValue::Vec3(a, b, c) => floats([Some(*a), Some(*b), Some(*c), None]),
        ParamValue::Color(a, b, c, d) => floats([Some(*a), Some(*b), Some(*c), Some(*d)]),
        _ => return None,
    })
}

pub(in crate::media) struct Scene {
    program: CompiledOperation,
    data: Vec<u8>,
    compiled: Mutex<Option<Compiled>>,
}
struct Compiled {
    extent: Extent2D,
    layers: Option<Arc<[Layer]>>,
}
struct Command {
    kind: u32,
    edges: [f32; 4],
    shape: f32,
    paint: CanvasPaint,
}

impl Scene {
    pub(super) fn capture(
        engine: &AppEngine,
        layout: &Layout,
        program: &CompiledOperation,
        owner: NodeId,
        samples: &Samples,
    ) -> Option<Self> {
        let mut data = vec![0; 8];
        layout.input.capture(engine, owner, samples, &mut data)?;
        Some(Self {
            data,
            program: program.clone(),
            compiled: Mutex::default(),
        })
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
        let mut data = self.data.clone();
        data[..4].copy_from_slice(&extent.width().to_le_bytes());
        data[4..8].copy_from_slice(&extent.height().to_le_bytes());
        let reply = self.program.run(&data).ok()?;
        if reply.len() > MAX_CANVAS_COMMANDS * COMMAND_BYTES || !reply.len().is_multiple_of(COMMAND_BYTES) {
            return None;
        }
        let commands = reply
            .chunks_exact(COMMAND_BYTES)
            .map(Command::decode)
            .collect::<Option<Vec<_>>>()?;
        commands.chunks(MAX_CANVAS_PRIMITIVES).map(compile_batch).collect()
    }
}

impl Command {
    fn decode(bytes: &[u8]) -> Option<Self> {
        let word = |index: usize| <[u8; 4]>::try_from(&bytes[index * 4..(index + 1) * 4]).unwrap();
        let kind = u32::from_le_bytes(word(0));
        let edges = std::array::from_fn(|index| f32::from_le_bytes(word(index + 1)));
        let [left, top, right, bottom] = edges;
        if !edges.iter().all(|value| (-2.0..=3.0).contains(value)) || right <= left || bottom <= top {
            return None;
        }
        let [r, g, b, a] = std::array::from_fn(|index| f32::from_le_bytes(word(index + 5)));
        let shape = f32::from_le_bytes(word(9));
        let paint = CanvasPaint::solid(LinearColor::from_straight(r, g, b, a).ok()?);
        Some(Self {
            kind,
            edges,
            shape,
            paint,
        })
    }
}

/// Map each packet to just the region it paints; the shared compositor clips off-canvas marks.
fn compile_batch(commands: &[Command]) -> Option<Layer> {
    let [left, top, right, bottom] = commands.iter().fold(
        [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        |bounds, command| {
            [
                bounds[0].min(command.edges[0]),
                bounds[1].min(command.edges[1]),
                bounds[2].max(command.edges[2]),
                bounds[3].max(command.edges[3]),
            ]
        },
    );
    let width = (right - left).max(0.0002);
    let height = (bottom - top).max(0.0002);
    let uv_x = |x: f32| ((x - left) / width).clamp(0.0, 1.0);
    let uv_y = |y: f32| ((y - top) / height).clamp(0.0, 1.0);
    let primitives = commands
        .iter()
        .map(|command| {
            let [x0, y0, x1, y1] = command.edges;
            let [x, y] = [uv_x(x0), uv_y(y0)];
            let bounds = UnitRect {
                x,
                y,
                width: uv_x(x1) - x,
                height: uv_y(y1) - y,
            };
            match command.kind {
                0 => CanvasPrimitive::rectangle(bounds, command.paint),
                1 => CanvasPrimitive::feathered_ellipse(bounds, Opacity::new(command.shape).ok()?, command.paint),
                2 => CanvasPrimitive::ellipse(bounds, command.shape, command.paint),
                _ => None,
            }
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
