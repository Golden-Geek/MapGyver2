use super::*;

pub(super) const MAX_CAMERA_FLARES: usize = 8;

#[derive(Clone, Copy, Debug)]
pub(super) struct Flare {
    streak: [f32; 4],
    axis: [f32; 4],
    ghost: [f32; 4],
    pattern: [f32; 4],
    spread: f32,
}

impl Flare {
    pub(super) fn read(light: &LightNode, engine: &AppEngine) -> Option<Self> {
        if !engine
            .nodes
            .get(light.streak_strength.id())?
            .node_data()
            .effective_enabled
        {
            return None;
        }
        let [r, g, b, a] = gpu::rgba(light.streak_color.get());
        let strength = a * light.streak_strength.get() as f32;
        let streak = [r * strength, g * strength, b * strength, 0.0];
        let [r, g, b, a] = gpu::rgba(light.ghost_color.get());
        let strength = a * light.ghost_strength.get() as f32;
        let ghost = [r * strength, g * strength, b * strength, light.ghost_size.get() as f32];
        let count = if ghost[..3] == [0.0; 3] {
            0.0
        } else {
            light.ghost_count.get() as f32
        };
        if streak[..3] == [0.0; 3] && count == 0.0 {
            return None;
        }
        let (sine, cosine) = (light.streak_angle.get().to_radians() as f32).sin_cos();
        Some(Self {
            streak,
            axis: [
                cosine,
                sine,
                light.streak_length.get() as f32,
                light.streak_width.get() as f32,
            ],
            ghost,
            pattern: [
                count,
                light.ghost_spacing.get() as f32,
                light.streak_glitch.get() as f32,
                light.streak_glitch_rate.get() as f32,
            ],
            spread: light.streak_spread.get() as f32,
        })
    }

    pub(super) fn registers(self, index: usize) -> [[f32; 4]; 5] {
        let mut streak = self.streak;
        streak[3] = index as f32;
        [
            streak,
            self.axis,
            self.ghost,
            self.pattern,
            [self.spread, 0.0, 0.0, 0.0],
        ]
    }
}

#[derive(Debug)]
pub(super) struct FlareFrame {
    pub(super) flares: Arc<[[[f32; 4]; 5]]>,
    pub(super) lights: Option<Arc<dyn ProcedureFrameParameters>>,
    pub(super) background: golden_video::LinearColor,
}

impl ProcedureFrameParameters for FlareFrame {
    fn apply(&self, time: TimeSnapshot, registers: &mut [[f32; 4]]) {
        if let Some(lights) = &self.lights {
            lights.apply(time, registers);
        }
        gpu::write_camera_flares(registers, &self.flares);
        registers[gpu::FORCE_EXTRAS + 5] = self.background.components();
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + size_of_val(self.flares.as_ref())
            + self.lights.as_ref().map_or(0, |frame| frame.retained_bytes())
    }
}
