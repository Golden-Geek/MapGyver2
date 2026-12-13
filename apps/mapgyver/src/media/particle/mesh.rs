//! Prepares static geometry and weighted birth tables for the particle compute shaders.
use super::EmitterNode;
use glam::Vec3;
use golden_video::image::{ImageData, ImageStream};
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(in crate::media) mod preparation;
mod procedural;
mod volume;

const TABLE_WIDTH: u32 = 1024;
const MAX_TRIANGLES: usize = 262_144;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Source {
    Torus { inner: u64, tube: u64 },
    Pyramid,
    Cone,
    Egg,
    Teapot,
    Custom(PathBuf),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u32)]
enum Mode {
    Vertices = 0,
    Edges = 1,
    Surface = 2,
    Volume = 3,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(in crate::media) struct Request {
    source: Source,
    mode: Mode,
    segments: usize,
    height: u32,
}

impl Request {
    pub(super) fn read(emitter: &EmitterNode, directory: Option<&Path>) -> Option<Self> {
        let segments = emitter.mesh_segments.get() as usize;
        let height = (emitter.mesh_height.get().min(f64::from(f32::MAX)) as f32).to_bits();
        let (source, segments, height) = match emitter.mesh_type.get_ref().as_str() {
            "Torus" => (
                Source::Torus {
                    inner: emitter.torus_inner_radius.get().to_bits(),
                    tube: emitter.torus_tube_radius.get().to_bits(),
                },
                segments,
                1.0f32.to_bits(),
            ),
            "Pyramid" => (Source::Pyramid, 4, height),
            "Cone" => (Source::Cone, segments, height),
            "Egg" => (Source::Egg, segments, height),
            "Teapot" => (Source::Teapot, segments, height),
            "Custom" => (
                Source::Custom(
                    super::super::assets::parse_file(emitter.mesh_file.get_ref().as_str())
                        .ok()??
                        .resolve(directory.unwrap_or_else(|| Path::new(""))),
                ),
                0,
                1.0f32.to_bits(),
            ),
            _ => return None,
        };
        let mode = match emitter.mesh_emission.get_ref().as_str() {
            "Vertices" => Mode::Vertices,
            "Edges" => Mode::Edges,
            "Volume" => Mode::Volume,
            _ => Mode::Surface,
        };
        Some(Self {
            source,
            mode,
            segments,
            height,
        })
    }

    pub(super) fn mode(&self) -> f32 {
        self.mode as u32 as f32
    }
}

#[derive(Debug)]
pub(in crate::media) struct Prepared {
    pub stream: ImageStream,
    pub entries: u32,
    pub half_extent: [f32; 3],
}

#[derive(Default)]
struct Geometry {
    vertices: Vec<Vec3>,
    faces: Vec<[u32; 3]>,
    lines: Vec<[u32; 2]>,
}

impl Geometry {
    fn weld(&mut self) {
        // STL and material/normal seams can repeat one geometric vertex many times.
        let mut ids = HashMap::new();
        let mut vertices = Vec::new();
        let remap = self
            .vertices
            .iter()
            .map(|point| {
                let key = point
                    .to_array()
                    .map(|axis| if axis == 0.0 { 0 } else { axis.to_bits() });
                *ids.entry(key).or_insert_with(|| {
                    let id = vertices.len() as u32;
                    vertices.push(*point);
                    id
                })
            })
            .collect::<Vec<_>>();
        for face in &mut self.faces {
            *face = face.map(|id| remap[id as usize]);
        }
        for edge in &mut self.lines {
            *edge = edge.map(|id| remap[id as usize]);
        }
        self.vertices = vertices;
        let mut faces = HashSet::new();
        self.faces.retain(|&face| {
            let [a, b, c] = face.map(|id| vertices_at(&self.vertices, id));
            let mut key = face;
            key.sort_unstable();
            triangle_area(a, b, c) > 0.0 && faces.insert(key)
        });
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        self.vertices.iter().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(low, high), &point| (low.min(point), high.max(point)),
        )
    }

    fn edges(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        self.faces
            .iter()
            .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
            .map(|mut edge| {
                edge.sort_unstable();
                edge
            })
    }
}

fn vertices_at(vertices: &[Vec3], index: u32) -> Vec3 {
    vertices[index as usize]
}

fn triangle_area(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let [a, b, c] = [a, b, c].map(|point| point.as_dvec3());
    (b - a).cross(c - a).length() * 0.5
}

fn import(path: &Path) -> Result<Geometry, String> {
    use polysmelt::{Keep, Loader, document::Pose};
    let metadata = path.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("select a mesh file no larger than 64 MiB".into());
    }
    let keep = Keep::MESHES
        .with_materials(false)
        .with_skins(false)
        .with_morph_targets(false)
        .with_max_triangles(MAX_TRIANGLES)
        .with_max_points(MAX_TRIANGLES);
    let document = Loader::new().keep(keep).open(path).map_err(|error| error.to_string())?;
    let mesh = document
        .flatten(Pose::Rest)
        .map_err(|error| error.to_string())?
        .ok_or("the mesh has no geometry")?;
    let mut geometry = Geometry::default();
    for primitive in mesh.prims {
        let base = geometry.vertices.len() as u32;
        geometry
            .vertices
            .extend(primitive.positions.into_iter().map(|[x, y, z]| Vec3::new(x, -z, y)));
        geometry.faces.extend(
            primitive
                .indices
                .chunks_exact(3)
                .map(|p| [base + p[0], base + p[1], base + p[2]]),
        );
        geometry
            .lines
            .extend(primitive.lines.chunks_exact(2).map(|p| [base + p[0], base + p[1]]));
    }
    if geometry.vertices.is_empty() || geometry.vertices.iter().any(|point| !point.is_finite()) {
        return Err("the mesh has no finite vertices".into());
    }
    let (low, high) = geometry.bounds();
    let [low, high] = [low, high].map(|point| point.as_dvec3());
    let center = 0.5 * (low + high);
    let half_extent = (0.5 * (high - low).max_element()).max(f64::MIN_POSITIVE);
    for point in &mut geometry.vertices {
        *point = ((point.as_dvec3() - center) / half_extent).as_vec3();
    }
    Ok(geometry)
}

type Sample<const N: usize> = ([Vec3; N], f64);

fn surface(geometry: &Geometry) -> impl Iterator<Item = Sample<3>> + '_ {
    geometry.faces.iter().map(|&face| {
        let [a, b, c] = face.map(|id| vertices_at(&geometry.vertices, id));
        ([a, b, c], triangle_area(a, b, c))
    })
}

fn edges(geometry: &Geometry) -> impl Iterator<Item = Sample<2>> + '_ {
    let mut seen = HashSet::new();
    geometry
        .edges()
        .chain(geometry.lines.iter().map(|&[a, b]| [a.min(b), a.max(b)]))
        .filter(move |&edge| edge[0] != edge[1] && seen.insert(edge))
        .map(|edge| {
            let [a, b] = edge.map(|id| vertices_at(&geometry.vertices, id));
            ([a, b], (b.as_dvec3() - a.as_dvec3()).length())
        })
}

fn prepare(request: &Request) -> Result<Prepared, String> {
    let mut parts = match &request.source {
        Source::Custom(path) => vec![import(path)?],
        source => procedural::generate(source, request.segments, f32::from_bits(request.height))?,
    };
    for part in &mut parts {
        part.weld();
    }
    let half_extent = parts
        .iter()
        .flat_map(|part| &part.vertices)
        .fold(Vec3::ZERO, |extent, point| extent.max(point.abs()))
        .max(Vec3::splat(f32::MIN_POSITIVE));
    match request.mode {
        Mode::Vertices => {
            let mut pixels = Vec::new();
            for point in parts.iter().flat_map(|part| &part.vertices) {
                write_point(&mut pixels, *point, half_extent);
            }
            let entries = pixels.len() / 8;
            publish(pixels, entries, half_extent)
        }
        Mode::Edges => weighted(parts.iter().flat_map(edges).collect(), half_extent),
        Mode::Surface => weighted(parts.iter().flat_map(surface).collect(), half_extent),
        Mode::Volume => weighted(volume::spans(&parts)?, half_extent),
    }
}

fn weighted<const N: usize>(samples: Vec<Sample<N>>, half_extent: Vec3) -> Result<Prepared, String> {
    let weights = samples.iter().map(|sample| sample.1).collect::<Vec<_>>();
    if samples.is_empty() {
        return Err("the mesh has no geometry for the selected emission mode".into());
    }
    let entries = samples.len();
    let mut pixels = Vec::with_capacity(entries * (8 + 8 * N));
    for ((points, _), (alias, probability)) in samples.into_iter().zip(alias_table(&weights)) {
        write_word(&mut pixels, alias as u32);
        write_word(&mut pixels, (probability * 16_777_215.0).round() as u32);
        for point in points {
            write_point(&mut pixels, point, half_extent);
        }
    }
    publish(pixels, entries, half_extent)
}

// Each equal-width slot either selects itself or passes its excess probability to its alias.
fn alias_table(weights: &[f64]) -> Vec<(usize, f64)> {
    let total: f64 = weights.iter().sum();
    let mut scaled = weights
        .iter()
        .map(|weight| weight * weights.len() as f64 / total)
        .collect::<Vec<_>>();
    let (mut small, mut large): (Vec<_>, Vec<_>) = (0..weights.len()).partition(|&id| scaled[id] < 1.0);
    let mut table = (0..weights.len()).map(|id| (id, 1.0)).collect::<Vec<_>>();
    while let (Some(&low), Some(&high)) = (small.last(), large.last()) {
        small.pop();
        large.pop();
        table[low] = (high, scaled[low]);
        scaled[high] -= 1.0 - scaled[low];
        if scaled[high] < 1.0 {
            small.push(high);
        } else {
            large.push(high);
        }
    }
    table
}

// Golden's public image-stream input is sRGBA8. Store three data bytes per opaque
// texel. D3D11 compute reads raw bytes; wgpu reverses the image-upload transfer.
fn write_word(pixels: &mut Vec<u8>, word: u32) {
    let [a, b, c, _] = word.to_le_bytes();
    pixels.extend([a, b, c, 255]);
}

fn write_point(pixels: &mut Vec<u8>, point: Vec3, half_extent: Vec3) {
    let quantized = (point / half_extent)
        .to_array()
        .map(|value| (value * 32767.0).round() as i32 + 32768);
    pixels.extend(quantized.map(|value| value as u8));
    pixels.push(255);
    pixels.extend(quantized.map(|value| (value >> 8) as u8));
    pixels.push(255);
}

fn publish(mut pixels: Vec<u8>, entries: usize, half_extent: Vec3) -> Result<Prepared, String> {
    let height = (pixels.len() / 4).div_ceil(TABLE_WIDTH as usize) as u32;
    let extent = Extent2D::new(TABLE_WIDTH, height).map_err(|error| error.to_string())?;
    pixels.resize(TABLE_WIDTH as usize * height as usize * 4, 0);
    let descriptor = TextureDescriptor {
        extent,
        format: PixelFormat::Rgba8Unorm,
        color_encoding: ColorEncoding::Srgb,
        alpha_mode: AlphaMode::Straight,
    };
    let stream = ImageStream::new(descriptor);
    stream.publish(Some(
        ImageData::new(descriptor, pixels).map_err(|error| error.to_string())?,
    ))?;
    Ok(Prepared {
        stream,
        entries: entries as u32,
        half_extent: half_extent.to_array(),
    })
}

#[cfg(test)]
#[path = "tests/mesh.rs"]
mod tests;
