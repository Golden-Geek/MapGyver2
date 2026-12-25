//! The package receives just numeric lanes. Row identity stays in the capture.
use super::*;
use crate::media::extensions::{geometry::vector as lane, input::choice_lane, source_contract::Column};
use std::collections::HashSet;

pub struct Draw {
    pub pose: Arc<Pose>,
    pub uniforms: Vec<[f32; 4]>,
    pub rows: Vec<[f32; 4]>,
    pub ids: Vec<NodeUuid>,
    width: usize,
}

impl Draw {
    pub fn guide_input(&self) -> serde_json::Value {
        let rows: Vec<_> = self.rows.chunks(self.width.max(1)).collect();
        serde_json::json!({"uniforms":self.uniforms, "rows":rows})
    }
}

impl Compiled {
    pub fn draw(&self, key: Sample, inputs: &Values, overrides: &Values) -> Result<Draw, String> {
        let pose = self.sample(key, inputs, overrides)?;
        let read = |id| lane(&pose.fields[&id]).ok_or("Numeric field exceeds GPU range");
        let mut uniforms = self
            .uniforms
            .iter()
            .map(|&id| read(id))
            .collect::<Result<Vec<_>, _>>()?;
        for (id, keys) in &self.uniform_choices {
            let value = choice_lane(&pose.fields[id], keys).ok_or("Expected enum uniform parameter")?;
            uniforms.push([value, 0., 0., 0.]);
        }
        for &(id, default) in &self.optional_uniforms {
            uniforms.push(id.map_or(Ok(default), read)?);
        }
        let width = self.columns.len();
        let mut rows = Vec::with_capacity(width * pose.draw_rows.len());
        let mut ids = Vec::with_capacity(pose.draw_rows.len());
        for &i in &pose.draw_rows {
            let row = &self.rows[i];
            ids.push(row.uuid);
            let world = pose.world[i];
            for (column, binding) in self.columns.iter().zip(&row.columns) {
                let value = match binding {
                    BoundColumn::Field(id) => read(*id)?,
                    BoundColumn::Scalar(value) => [*value, 0., 0., 0.],
                    BoundColumn::Computed => match column {
                        Column::WorldPosition => world.origin.as_vec3().extend(0.).to_array(),
                        Column::WorldRotation => world.rotation.as_quat().to_array(),
                        Column::WorldScale => [world.scale as f32, 0., 0., 0.],
                        _ => return Err("Missing numeric column".into()),
                    },
                };
                if !value.iter().all(|n| n.is_finite()) || (matches!(column, Column::WorldScale) && value[0] <= 0.) {
                    return Err("World transform exceeds GPU range".into());
                }
                rows.push(value);
            }
        }
        Ok(Draw {
            pose,
            uniforms,
            rows,
            ids,
            width,
        })
    }

    /// The live procedure has a fixed texture extent. Reserve space only for
    /// active rows that are drawable now or can switch on during playback.
    pub(in crate::media::extensions::geometry) fn capacity(&self, pose: &Pose) -> usize {
        let animated: HashSet<_> = self.tracks.iter().map(|(id, _)| *id).collect();
        self.rows
            .iter()
            .enumerate()
            .filter(|(i, row)| {
                pose.drawable[*i]
                    || (pose.active[*i]
                        && row.surface_ready
                        && row.spatial.as_ref().is_some_and(|s| animated.contains(&s.drawable)))
            })
            .count()
    }

    pub(in crate::media::extensions::geometry) fn retained_bytes(&self) -> usize {
        // Include cached pose and packed sample, indices, and curve storage.
        let row = size_of::<Row>()
            + size_of::<Transform>()
            + 2 * size_of::<Option<Bounds>>()
            + 2 * size_of::<NodeUuid>()
            + size_of::<[usize; 8]>()
            + self.columns.len() * (size_of::<BoundColumn>() + 16);
        size_of::<Self>()
            + row * self.rows.capacity()
            + 3 * self.base.capacity() * size_of::<(NodeId, ParamValue)>()
            + self.uniform_choices.capacity() * size_of::<(NodeId, Vec<LocalId>)>()
            + self.optional_uniforms.capacity() * size_of::<(Option<NodeId>, [f32; 4])>()
            + self
                .uniform_choices
                .iter()
                .map(|(_, keys)| {
                    keys.capacity() * size_of::<LocalId>() + keys.iter().map(|key| key.as_str().len()).sum::<usize>()
                })
                .sum::<usize>()
            + self
                .tracks
                .iter()
                .map(|(_, track)| track.retained_bytes())
                .sum::<usize>()
    }
}
