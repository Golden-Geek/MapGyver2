//! Common scalar columns for PLY and PCD. Input is consumed one batch at a time.
use super::*;
type Sample = ([f64; 3], [u16; 3]);
#[derive(Clone, Copy)]
struct Column {
    offset: usize,
    index: usize,
    kind: u8,
    width: usize,
}
pub(super) struct Table {
    pub start: u64,
    pub count: u64,
    pub stride: usize,
    xyz: [Column; 3],
    rgb: Option<[Column; 3]>,
    packed: Option<Column>,
}
impl Table {
    pub fn open(pcd: bool) -> Result<Self> {
        let header = bytes(0, 0, 65536)?;
        let mut start = 0;
        let mut cols = vec![];
        let mut names = vec![];
        let mut sizes = vec![];
        let mut types = vec![];
        let mut count = 0;
        let mut binary = false;
        let mut end = false;
        let mut vertex = false;
        for line in header.split_inclusive(|c| *c == 10) {
            start += line.len() as u64;
            let text = std::str::from_utf8(line)
                .map_err(|_| "Invalid header")?
                .trim()
                .to_ascii_lowercase();
            let words: Vec<_> = text.split_whitespace().collect();
            if pcd {
                match words.as_slice() {
                    ["fields", rest @ ..] => names = rest.iter().map(|s| s.to_string()).collect(),
                    ["size", rest @ ..] => {
                        sizes = rest.iter().map(|s| s.parse::<usize>().unwrap_or_default()).collect()
                    }
                    ["type", rest @ ..] => types = rest.iter().map(|s| s.as_bytes()[0]).collect(),
                    ["count", rest @ ..] if rest.iter().any(|v| *v != "1") => return Err("Expected scalar PCD fields"),
                    ["points", n] => count = n.parse().map_err(|_| "Invalid PCD count")?,
                    ["data", format] => {
                        binary = match *format {
                            "binary" => true,
                            "ascii" => false,
                            _ => return Err("Use the package converter for compressed PCD"),
                        };
                        if names.len() != sizes.len() || names.len() != types.len() {
                            return Err("Mismatched PCD header");
                        }
                        for (i, name) in names.iter().enumerate() {
                            cols.push((name.clone(), types[i], sizes[i]));
                        }
                        end = true;
                        break;
                    }
                    _ => (),
                }
            } else {
                match words.as_slice() {
                    ["format", format, _] => {
                        binary = match *format {
                            "ascii" => false,
                            "binary_little_endian" => true,
                            _ => return Err("Unsupported PLY endianness"),
                        }
                    }
                    ["element", "vertex", n] => {
                        count = n.parse().map_err(|_| "Invalid PLY count")?;
                        vertex = true
                    }
                    ["element", _, _] => {
                        if count == 0 {
                            return Err("Expected PLY vertices first");
                        }
                        vertex = false
                    }
                    ["property", ty, name] if vertex => {
                        let (k, width) = match *ty {
                            "float" | "float32" => (b'f', 4),
                            "double" | "float64" => (b'f', 8),
                            "uchar" | "uint8" => (b'u', 1),
                            "ushort" | "uint16" => (b'u', 2),
                            "uint" | "uint32" => (b'u', 4),
                            "char" | "int8" => (b'i', 1),
                            "short" | "int16" => (b'i', 2),
                            "int" | "int32" => (b'i', 4),
                            _ => return Err("Unsupported PLY type"),
                        };
                        cols.push((name.to_string(), k, width));
                    }
                    ["property", ..] if vertex => return Err("List-valued vertex properties are unsupported"),
                    ["end_header"] => {
                        end = true;
                        break;
                    }
                    _ => (),
                }
            }
        }
        if !end || count == 0 || cols.len() > 128 {
            return Err("Invalid or oversized point table");
        }
        let mut fields = HashMap::new();
        let mut offset = 0;
        for (index, (name, kind, width)) in cols.into_iter().enumerate() {
            if !matches!((kind, width), (b'f', 4 | 8) | (b'u' | b'i', 1 | 2 | 4)) {
                return Err("Unsupported scalar width");
            }
            fields.insert(
                name,
                Column {
                    offset,
                    index,
                    kind,
                    width,
                },
            );
            offset += width;
        }
        let triple = |a: &str, b: &str, c: &str| Some([*fields.get(a)?, *fields.get(b)?, *fields.get(c)?]);
        Ok(Self {
            start,
            count,
            stride: if binary { offset } else { 0 },
            xyz: triple("x", "y", "z").ok_or("Missing XYZ")?,
            rgb: triple("red", "green", "blue").or_else(|| triple("r", "g", "b")),
            packed: fields.get("rgb").or_else(|| fields.get("rgba")).copied(),
        })
    }
    fn sample(&self, get: impl Fn(Column) -> f64) -> Sample {
        let xyz = self.xyz.map(&get);
        let rgb = if let Some(cols) = self.rgb {
            cols.map(|c| {
                let v = get(c);
                if c.kind == b'f' {
                    (v * 65535.) as u16
                } else if c.width == 1 {
                    v as u16 * 257
                } else {
                    v as u16
                }
            })
        } else if let Some(col) = self.packed {
            let v = if col.kind == b'f' {
                (get(col) as f32).to_bits()
            } else {
                get(col) as u32
            };
            [16, 8, 0].map(|i| ((v >> i) & 255) as u16 * 257)
        } else {
            [65535; 3]
        };
        (xyz, rgb)
    }
    pub fn binary(&self, row: &[u8]) -> Sample {
        self.sample(|c| {
            let b = &row[c.offset..];
            match (c.kind, c.width) {
                (b'f', 4) => f32::from_bits(u32le(b)) as f64,
                (b'f', 8) => f64::from_bits(u64le(b)),
                (b'u', 1) => b[0] as f64,
                (b'u', 2) => u16le(b) as f64,
                (b'u', 4) => u32le(b) as f64,
                (b'i', 1) => b[0] as i8 as f64,
                (b'i', 2) => u16le(b) as i16 as f64,
                (b'i', 4) => u32le(b) as i32 as f64,
                _ => unreachable!(),
            }
        })
    }
    pub fn ascii(&self, line: &str) -> Result<Sample> {
        let mut values = [0.; 128];
        let mut len = 0;
        for v in line.split_ascii_whitespace().take(128) {
            values[len] = v.parse().map_err(|_| "Invalid numeric field")?;
            len += 1
        }
        if self
            .xyz
            .iter()
            .chain(self.rgb.iter().flatten())
            .chain(self.packed.iter())
            .any(|c| c.index >= len)
        {
            return Err("Incomplete vertex");
        }
        Ok(self.sample(|c| values[c.index]))
    }
}
