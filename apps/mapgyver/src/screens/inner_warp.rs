//! Surface-local authoring, evaluated before the four-corner homography.

use super::protocol::{Point, SurfaceDefinition};
use golden_video::{
    Extent2D,
    plan::{ProjectiveMapping, WarpMesh},
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const MIN_SEGMENTS: u8 = 2;
pub(super) const MAX_SEGMENTS: u8 = 8;
pub(super) const MAX_POINTS: usize = 32;
const MIN_SPACING: f64 = 0.001;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum InnerWarpMode {
    #[default]
    Off,
    Grid,
    CustomPoints,
}

impl InnerWarpMode {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Grid => "Grid",
            Self::CustomPoints => "CustomPoints",
        }
    }

    pub(super) fn from_key(key: &str) -> Option<Self> {
        [Self::Off, Self::Grid, Self::CustomPoints]
            .into_iter()
            .find(|mode| mode.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct GridWarp {
    pub x: u8,
    pub y: u8,
    /// Row-major displacement from the regular grid, including its four corner knots.
    pub offsets: Vec<Point>,
}

impl Default for GridWarp {
    fn default() -> Self {
        Self {
            x: 2,
            y: 2,
            offsets: vec![zero(); 9],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct CustomWarpPoint {
    #[ts(type = "string")]
    pub id: uuid::Uuid,
    pub source: Point,
    pub destination: Point,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct InnerWarp {
    pub mode: InnerWarpMode,
    pub grid: GridWarp,
    pub custom_points: Vec<CustomWarpPoint>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "kind")]
pub enum InnerWarpEdit {
    SetMode {
        mode: InnerWarpMode,
    },
    ResizeGrid {
        x: u8,
        y: u8,
    },
    AddPoint {
        source: Point,
    },
    RemovePoint {
        #[ts(type = "string")]
        id: uuid::Uuid,
    },
    ResetHandle {
        handle: InnerWarpHandle,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind")]
pub enum InnerWarpHandle {
    Grid {
        x: u8,
        y: u8,
        column: u8,
        row: u8,
    },
    CustomPoint {
        #[ts(type = "string")]
        id: uuid::Uuid,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct WarpGuides {
    /// Curved boundary, sampled in screen coordinates. The closing point is implicit.
    pub outline: Vec<Point>,
    pub lines: Vec<Vec<Point>>,
    pub handles: Vec<WarpGuideHandle>,
    pub corners_valid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct WarpGuideHandle {
    pub handle: InnerWarpHandle,
    pub point: Point,
}

impl InnerWarp {
    pub(super) fn decode(value: &str) -> Result<Self, String> {
        if value.is_empty() {
            return Ok(Self::default());
        }
        if value.len() > 16_384 {
            return Err("inner warp exceeds its storage limit".into());
        }
        let warp: Self = serde_json::from_str(value).map_err(|error| error.to_string())?;
        warp.validate()?;
        Ok(warp)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        self.grid.validate()?;
        if self.custom_points.len() > MAX_POINTS {
            return Err("an inner warp supports up to 32 custom points".into());
        }
        for (index, point) in self.custom_points.iter().enumerate() {
            if !inside(point.source) || !finite(point.destination) || point.id.is_nil() {
                return Err("custom points require a finite destination and an anchor inside the crop".into());
            }
            if self.custom_points[..index]
                .iter()
                .any(|other| other.id == point.id || distance(pair(other.source), pair(point.source)) < MIN_SPACING)
            {
                return Err("custom points must have distinct, separated anchors".into());
            }
        }
        Ok(())
    }

    pub(super) fn edit(&mut self, edit: InnerWarpEdit) -> Result<(), String> {
        match edit {
            InnerWarpEdit::SetMode { mode } => self.mode = mode,
            InnerWarpEdit::ResizeGrid { x, y } => {
                if self.mode != InnerWarpMode::Grid || !valid_segments(x) || !valid_segments(y) {
                    return Err("select Grid and use 2–8 segments per axis".into());
                }
                self.grid = self.grid.resized(x, y);
            }
            InnerWarpEdit::AddPoint { source } => {
                self.require_custom()?;
                if !inside(source) {
                    return Err("place the custom point inside the source crop".into());
                }
                let [u, v] = pair(source);
                let destination = self.spline()?.map_or(source, |spline| point(spline.map(u, v)));
                self.custom_points.push(CustomWarpPoint {
                    id: uuid::Uuid::new_v4(),
                    source,
                    destination,
                });
            }
            InnerWarpEdit::RemovePoint { id } => {
                self.require_custom()?;
                let index = self
                    .custom_points
                    .iter()
                    .position(|point| point.id == id)
                    .ok_or("custom warp point no longer exists")?;
                self.custom_points.remove(index);
            }
            InnerWarpEdit::ResetHandle { handle } => match handle {
                InnerWarpHandle::Grid { x, y, column, row } => {
                    *self.grid_handle(x, y, column, row)? = zero();
                }
                InnerWarpHandle::CustomPoint { id } => {
                    let point = self.custom_point_mut(id)?;
                    point.destination = point.source;
                }
            },
        }
        self.validate()
    }

    pub(super) fn move_handle(
        &mut self,
        definition: &SurfaceDefinition,
        handle: InnerWarpHandle,
        target: Point,
    ) -> Result<(), String> {
        let [u, v] = ProjectiveMapping::new(definition.crop, definition.quad)
            .ok()
            .and_then(|mapping| mapping.local(target))
            .ok_or("the current corner perspective cannot reach this position")?;
        match handle {
            InnerWarpHandle::Grid { x, y, column, row } => {
                let offset = self.grid_handle(x, y, column, row)?;
                let [source_x, source_y] = grid_point(x, y, column, row);
                let [u, v] = [f64::from(u), f64::from(v)];
                *offset = point([u - source_x, v - source_y]);
            }
            InnerWarpHandle::CustomPoint { id } => {
                self.custom_point_mut(id)?.destination = Point { x: u, y: v };
            }
        }
        self.validate()
    }

    pub(super) fn move_anchor(&mut self, id: uuid::Uuid, source: Point) -> Result<(), String> {
        self.custom_point_mut(id)?.source = source;
        self.validate()
    }

    fn grid_handle(&mut self, x: u8, y: u8, column: u8, row: u8) -> Result<&mut Point, String> {
        if self.mode != InnerWarpMode::Grid || [x, y] != [self.grid.x, self.grid.y] || column > x || row > y {
            return Err("grid warp handle no longer exists".into());
        }
        Ok(&mut self.grid.offsets[index(x, column, row)])
    }

    fn custom_point_mut(&mut self, id: uuid::Uuid) -> Result<&mut CustomWarpPoint, String> {
        self.require_custom()?;
        self.custom_points
            .iter_mut()
            .find(|point| point.id == id)
            .ok_or_else(|| "custom warp point no longer exists".into())
    }

    fn require_custom(&self) -> Result<(), String> {
        if self.mode == InnerWarpMode::CustomPoints {
            Ok(())
        } else {
            Err("select Custom Points first".into())
        }
    }

    pub(super) fn spline(&self) -> Result<Option<Spline>, String> {
        match self.mode {
            InnerWarpMode::Grid if self.grid.offsets.iter().any(|p| *p != zero()) => {
                Ok(Some(Spline::Grid(GridSpline::new(&self.grid))))
            }
            InnerWarpMode::CustomPoints if self.custom_points.iter().any(|p| p.source != p.destination) => {
                CustomSpline::new(&self.custom_points).map(|spline| Some(Spline::Custom(spline)))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn mapping(
        &self,
        definition: &SurfaceDefinition,
        extent: Extent2D,
    ) -> Result<ProjectiveMapping, String> {
        let mapping = ProjectiveMapping::new(definition.crop, definition.quad).map_err(|error| error.to_string())?;
        let Some(spline) = self.spline()? else {
            return Ok(mapping);
        };
        let axes = if self.mode == InnerWarpMode::Grid {
            [self.grid.x * 2, self.grid.y * 2]
        } else {
            [8, 8]
        };
        let mesh =
            WarpMesh::tessellate(&mapping, extent, axes, |u, v| spline.map(u, v)).map_err(|error| error.to_string())?;
        Ok(mapping.with_mesh(mesh))
    }

    pub(super) fn contains(&self, definition: &SurfaceDefinition, point: Point) -> bool {
        if self.mode == InnerWarpMode::Off {
            return ProjectiveMapping::new(definition.crop, definition.quad)
                .is_ok_and(|mapping| mapping.source_coordinate(point).is_some());
        }
        let (valid, guides) = self.guides(definition);
        valid
            && if guides.outline.is_empty() {
                ProjectiveMapping::new(definition.crop, definition.quad)
                    .is_ok_and(|mapping| mapping.source_coordinate(point).is_some())
            } else {
                contains_point(&guides.outline, point)
            }
    }

    pub(super) fn guides(&self, definition: &SurfaceDefinition) -> (bool, WarpGuides) {
        let Ok(mapping) = ProjectiveMapping::new(definition.crop, definition.quad) else {
            return (false, WarpGuides::default());
        };
        let mut guides = WarpGuides {
            corners_valid: true,
            ..WarpGuides::default()
        };
        let spline = self.spline();
        let rows = mapping.forward_rows();
        let project = |local: [f64; 2]| project(rows, local);
        let map = |u, v| {
            spline
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .map_or([u, v], |spline| spline.map(u, v))
        };
        match self.mode {
            InnerWarpMode::Off => return (true, guides),
            InnerWarpMode::Grid => {
                let GridWarp { x, y, ref offsets } = self.grid;
                let trace = |f: &dyn Fn(f64) -> [f64; 2]| -> Vec<Point> {
                    (0..=32).filter_map(|step| project(f(f64::from(step) / 32.0))).collect()
                };
                for row in 0..=y {
                    let v = f64::from(row) / f64::from(y);
                    guides.lines.push(trace(&|u| map(u, v)));
                }
                for column in 0..=x {
                    let u = f64::from(column) / f64::from(x);
                    guides.lines.push(trace(&|v| map(u, v)));
                }
                for row in 0..=y {
                    for column in 0..=x {
                        let [u, v] = grid_point(x, y, column, row);
                        let [dx, dy] = pair(offsets[index(x, column, row)]);
                        if let Some(point) = project([u + dx, v + dy]) {
                            guides.handles.push(WarpGuideHandle {
                                handle: InnerWarpHandle::Grid { x, y, column, row },
                                point,
                            });
                        }
                    }
                }
            }
            InnerWarpMode::CustomPoints => {
                guides.handles.extend(self.custom_points.iter().filter_map(|anchor| {
                    Some(WarpGuideHandle {
                        handle: InnerWarpHandle::CustomPoint { id: anchor.id },
                        point: project(pair(anchor.destination))?,
                    })
                }));
            }
        }
        let boundary = if self.mode == InnerWarpMode::Grid && spline.as_ref().is_ok_and(Option::is_some) {
            boundary(&map)
        } else {
            Vec::new()
        };
        guides.outline = boundary.iter().filter_map(|p| project(*p)).collect();
        let boundary_valid = guides.outline.len() == boundary.len();
        if !boundary_valid {
            guides.outline.clear();
        }
        let valid =
            spline.is_ok() && boundary_valid && spline.ok().flatten().is_none_or(|spline| spline.valid_orientation());
        (valid, guides)
    }
}

fn contains_point(outline: &[Point], point: Point) -> bool {
    let mut inside = false;
    for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y) && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

impl GridWarp {
    pub(super) fn resized(&self, x: u8, y: u8) -> Self {
        if [x, y] == [self.x, self.y] {
            return self.clone();
        }
        let old = GridSpline::new(self);
        let offsets = (0..=y)
            .flat_map(|row| (0..=x).map(move |column| (column, row)))
            .map(|(column, row)| {
                let [u, v] = grid_point(x, y, column, row);
                point(old.offset(u, v))
            })
            .collect();
        Self { x, y, offsets }
    }

    pub(super) fn offset(&self, column: u8, row: u8) -> Point {
        if column > self.x || row > self.y {
            return zero();
        }
        self.offsets[index(self.x, column, row)]
    }

    fn validate(&self) -> Result<(), String> {
        if !valid_segments(self.x)
            || !valid_segments(self.y)
            || self.offsets.len() != (usize::from(self.x) + 1) * (usize::from(self.y) + 1)
            || self.offsets.iter().any(|offset| !finite(*offset))
        {
            return Err("invalid grid warp resolution or coordinates".into());
        }
        Ok(())
    }
}

pub(super) enum Spline {
    Grid(GridSpline),
    Custom(CustomSpline),
}

impl Spline {
    pub(super) fn map(&self, u: f64, v: f64) -> [f64; 2] {
        let [x, y] = match self {
            Self::Grid(grid) => grid.offset(u, v),
            Self::Custom(custom) => custom.offset(u, v),
        };
        [u + x, v + y]
    }

    fn valid_orientation(&self) -> bool {
        const STEPS: usize = 24;
        let stride = STEPS + 1;
        let points: Vec<_> = (0..stride)
            .flat_map(|y| (0..stride).map(move |x| self.map(x as f64 / STEPS as f64, y as f64 / STEPS as f64)))
            .collect();
        for y in 0..STEPS {
            for x in 0..STEPS {
                let [a, b, c, d] = [0, 1, stride + 1, stride].map(|i| points[y * stride + x + i]);
                if !(area(a, b, c) > 0.0 && area(a, c, d) > 0.0) {
                    return false;
                }
            }
        }
        true
    }
}

fn boundary(map: &dyn Fn(f64, f64) -> [f64; 2]) -> Vec<[f64; 2]> {
    (0..4)
        .flat_map(|edge| {
            (0..32).map(move |step| {
                let t = f64::from(step) / 32.0;
                match edge {
                    0 => map(t, 0.0),
                    1 => map(1.0, t),
                    2 => map(1.0 - t, 1.0),
                    _ => map(0.0, 1.0 - t),
                }
            })
        })
        .collect()
}

pub(super) fn project(rows: [[f64; 3]; 3], [u, v]: [f64; 2]) -> Option<Point> {
    let [x, y, w] = rows.map(|[a, b, c]| a * u + b * v + c);
    let p = point([x / w, y / w]);
    (w > 0.0 && finite(p)).then_some(p)
}

pub(super) struct GridSpline {
    x: u8,
    y: u8,
    patches: Vec<[[[f64; 2]; 4]; 4]>,
}

impl GridSpline {
    fn new(grid: &GridWarp) -> Self {
        let columns = usize::from(grid.x);
        let rows = usize::from(grid.y);
        let horizontal: Vec<_> = grid
            .offsets
            .chunks_exact(columns + 1)
            .map(|row| cubic_segments(&row.iter().copied().map(pair).collect::<Vec<_>>()))
            .collect();
        let mut patches = vec![[[[0.0; 2]; 4]; 4]; columns * rows];
        for column in 0..columns {
            for power in 0..4 {
                let knots = horizontal.iter().map(|row| row[column][power]).collect::<Vec<_>>();
                for (row, coefficients) in cubic_segments(&knots).into_iter().enumerate() {
                    patches[row * columns + column][power] = coefficients;
                }
            }
        }
        Self {
            x: grid.x,
            y: grid.y,
            patches,
        }
    }

    fn offset(&self, u: f64, v: f64) -> [f64; 2] {
        let (column, u) = segment(self.x, u);
        let (row, v) = segment(self.y, v);
        let patch = &self.patches[row * usize::from(self.x) + column];
        polynomial(&patch.map(|column| polynomial(&column, v)), u)
    }
}

fn segment(count: u8, unit: f64) -> (usize, f64) {
    let position = unit * f64::from(count);
    let index = (position as usize).min(usize::from(count) - 1);
    (index, position - index as f64)
}

fn polynomial(coefficients: &[[f64; 2]; 4], t: f64) -> [f64; 2] {
    std::array::from_fn(|axis| {
        ((coefficients[3][axis] * t + coefficients[2][axis]) * t + coefficients[1][axis]) * t + coefficients[0][axis]
    })
}

/// Prepare the two displacement components together. Each mesh sample then evaluates one bicubic patch.
fn cubic_segments(knots: &[[f64; 2]]) -> Vec<[[f64; 2]; 4]> {
    let n = knots.len() - 1;
    let mut second = [[0.0; 2]; 9];
    let mut diagonal = [4.0; 9];
    for row in 1..n {
        if row > 1 {
            diagonal[row] -= 1.0 / diagonal[row - 1];
        }
        for axis in 0..2 {
            second[row][axis] = 6.0 * (knots[row - 1][axis] - 2.0 * knots[row][axis] + knots[row + 1][axis])
                - second[row - 1][axis] / diagonal[row - 1];
        }
    }
    for row in (1..n).rev() {
        for axis in 0..2 {
            second[row][axis] = (second[row][axis] - second[row + 1][axis]) / diagonal[row];
        }
    }
    (0..n)
        .map(|i| {
            [
                knots[i],
                std::array::from_fn(|axis| {
                    knots[i + 1][axis] - knots[i][axis] - (2.0 * second[i][axis] + second[i + 1][axis]) / 6.0
                }),
                second[i].map(|value| value * 0.5),
                std::array::from_fn(|axis| (second[i + 1][axis] - second[i][axis]) / 6.0),
            ]
        })
        .collect()
}

pub(super) struct CustomSpline {
    anchors: Vec<[f64; 2]>,
    coefficients: Vec<[f64; 2]>,
}

impl CustomSpline {
    fn new(points: &[CustomWarpPoint]) -> Result<Self, String> {
        let anchors: Vec<_> = points.iter().map(|anchor| pair(anchor.source)).collect();
        let n = anchors.len();
        // The Wendland C2 kernel is positive definite for distinct anchors in this domain.
        let mut lower = vec![vec![0.0; n]; n];
        for row in 0..n {
            for col in 0..=row {
                let remainder = kernel(distance(anchors[row], anchors[col]))
                    - (0..col).map(|k| lower[row][k] * lower[col][k]).sum::<f64>();
                if row == col {
                    if remainder <= 1.0e-12 {
                        return Err("custom warp anchors are too close to solve".into());
                    }
                    lower[row][col] = remainder.sqrt();
                } else {
                    lower[row][col] = remainder / lower[col][col];
                }
            }
        }
        let mut coefficients = vec![[0.0; 2]; n];
        for axis in 0..2 {
            for row in 0..n {
                let p = anchors[row];
                let delta = (pair(points[row].destination)[axis] - p[axis]) / envelope(p);
                let preceding = (0..row).map(|k| lower[row][k] * coefficients[k][axis]).sum::<f64>();
                coefficients[row][axis] = (delta - preceding) / lower[row][row];
            }
            for row in (0..n).rev() {
                let following = (row + 1..n).map(|k| lower[k][row] * coefficients[k][axis]).sum::<f64>();
                coefficients[row][axis] = (coefficients[row][axis] - following) / lower[row][row];
            }
        }
        Ok(Self { anchors, coefficients })
    }

    fn offset(&self, u: f64, v: f64) -> [f64; 2] {
        let edge_weight = envelope([u, v]);
        let mut result = [0.0; 2];
        if edge_weight == 0.0 {
            return result;
        }
        for ([anchor_x, anchor_y], [x, y]) in self.anchors.iter().zip(&self.coefficients) {
            let dx = u - anchor_x;
            let dy = v - anchor_y;
            let squared_distance = dx * dx + dy * dy;
            if squared_distance >= 1.0 {
                continue;
            }
            let weight = kernel(squared_distance.sqrt());
            result[0] += weight * x;
            result[1] += weight * y;
        }
        result.map(|value| value * edge_weight)
    }
}

fn envelope([u, v]: [f64; 2]) -> f64 {
    16.0 * u * (1.0 - u) * v * (1.0 - v)
}
fn kernel(r: f64) -> f64 {
    (1.0 - r).max(0.0).powi(4) * (4.0 * r + 1.0)
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn area(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn grid_point(x: u8, y: u8, column: u8, row: u8) -> [f64; 2] {
    [f64::from(column) / f64::from(x), f64::from(row) / f64::from(y)]
}
fn index(x: u8, column: u8, row: u8) -> usize {
    usize::from(row) * (usize::from(x) + 1) + usize::from(column)
}
pub(super) fn valid_segments(count: u8) -> bool {
    (MIN_SEGMENTS..=MAX_SEGMENTS).contains(&count)
}
pub(super) fn inside(point: Point) -> bool {
    [point.x, point.y].iter().all(|value| *value > 0.0 && *value < 1.0)
}
pub(super) fn finite(point: Point) -> bool {
    point.x.is_finite() && point.y.is_finite()
}
fn pair(p: Point) -> [f64; 2] {
    [f64::from(p.x), f64::from(p.y)]
}
fn point([x, y]: [f64; 2]) -> Point {
    Point {
        x: x as f32,
        y: y as f32,
    }
}
fn zero() -> Point {
    Point { x: 0.0, y: 0.0 }
}
