//! Drawing's package-defined brush model. The output is a list of canvas commands.

const MAX_COMMANDS: usize = 8192;

#[unsafe(no_mangle)]
pub extern "C" fn golden_alloc(bytes: u32) -> u32 {
    Box::leak(vec![0u8; bytes as usize].into_boxed_slice()).as_mut_ptr() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn render(address: u32, length: u32) -> u64 {
    let input = unsafe { std::slice::from_raw_parts(address as *const u8, length as usize) };
    let Some(commands) = render_input(input) else { return 0 };
    let len = commands.len() as u64;
    let output = Box::leak(commands.into_boxed_slice());
    (output.as_ptr() as u64) << 32 | len
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn word(&mut self) -> Option<[u8; 4]> {
        let (word, remaining) = self.0.split_at_checked(4)?;
        self.0 = remaining;
        word.try_into().ok()
    }

    fn uint(&mut self) -> Option<u32> {
        self.word().map(u32::from_le_bytes)
    }

    fn float(&mut self) -> Option<f32> {
        let value = f32::from_le_bytes(self.word()?);
        value.is_finite().then(|| value.clamp(0.0, 1.0))
    }

    fn sample(&mut self) -> Option<[f32; 3]> {
        Some([self.float()?, self.float()?, self.float()?])
    }
}

fn render_input(input: &[u8]) -> Option<Vec<u8>> {
    let mut input = Reader(input);
    let width = input.uint()? as f32;
    let height = input.uint()? as f32;
    let short = width.min(height);
    let axes = [short / width, short / height];
    let mut commands = Vec::new();
    for _ in 0..input.uint()? {
        let radius = input.float()?.clamp(0.001, 0.2);
        let color = [input.float()?, input.float()?, input.float()?, input.float()?];
        let wetness = input.float()?;
        let spacing = (radius * 0.20).max(0.45 / short);
        let has_paint = color[3] > 0.0;
        let mut previous: Option<[f32; 3]> = None;
        for _ in 0..input.uint()? {
            let point = input.sample()?;
            if has_paint {
                if let Some(from) = previous {
                    let distance = ((point[0] - from[0]) / axes[0]).hypot((point[1] - from[1]) / axes[1]);
                    let steps = (distance / spacing).ceil() as usize;
                    if steps > MAX_COMMANDS - commands.len() / 40 {
                        return None;
                    }
                    for index in 1..=steps {
                        let t = index as f32 / steps as f32;
                        let sample = std::array::from_fn(|axis| (point[axis] - from[axis]).mul_add(t, from[axis]));
                        dab(sample, axes, radius, wetness, color, &mut commands)?;
                    }
                    if distance == 0.0 && point[2] > from[2] {
                        dab(point, axes, radius, wetness, color, &mut commands)?;
                    }
                } else {
                    dab(point, axes, radius, wetness, color, &mut commands)?;
                }
            }
            previous = Some(point);
        }
    }
    input.0.is_empty().then_some(commands)
}

fn dab([x, y, pressure]: [f32; 3], axes: [f32; 2], radius: f32, wetness: f32, [r, g, b, a]: [f32; 4], out: &mut Vec<u8>) -> Option<()> {
    if out.len() >= 40 * MAX_COMMANDS {
        return None;
    }
    let radius = radius * (0.25 + 0.75 * pressure) * (0.8 + 0.2 * wetness);
    let [rx, ry] = axes.map(|axis| radius * axis);
    let opacity = a * (0.10 + 0.72 * wetness) * (0.4 + 0.6 * pressure);
    let hardness = 0.86 - wetness * 0.56;
    out.extend_from_slice(&1u32.to_le_bytes());
    for value in [x - rx, y - ry, x + rx, y + ry, r, g, b, opacity, hardness] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    Some(())
}
