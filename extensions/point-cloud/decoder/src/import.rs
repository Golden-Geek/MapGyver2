//! Stream raw coordinates into a reusable three-file Potree 2 cache.
//! The first pass finds bounds, the second assigns contiguous ranges to nodes,
//! the last writes records into those ranges. Memory scales with nodes.
use super::*;
use serde_json::json;
#[link(wasm_import_module = "scene")]
extern "C" {
    fn write(file: u32, offset: u64, src: *const u8, len: usize) -> i32;
}
fn emit(file: u32, offset: u64, data: &[u8]) -> Result<()> {
    if unsafe { write(file, offset, data.as_ptr(), data.len()) } != data.len() as i32 {
        return Err("Scene cache write failed");
    }
    Ok(())
}
const BATCH: usize = 1 << 20;
type XYZ = [f64; 3];
type Color = [u16; 3];
use std::io::{self, BufReader, Read, Seek, SeekFrom};
struct Source(u64);
impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = unsafe { read(0, self.0, out.as_mut_ptr(), out.len()) };
        if n < 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.0 += n as u64;
        Ok(n as usize)
    }
}
impl Seek for Source {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0 = match pos {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(n) => self.0.checked_add_signed(n).ok_or(io::ErrorKind::InvalidInput)?,
            SeekFrom::End(delta) => {
                let header = bytes(0, 0, 24).map_err(|_| io::ErrorKind::InvalidInput)?;
                if !header.starts_with(b"ASTM-E57") || header.len() != 24 {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                u64le(&header[16..])
                    .checked_add_signed(delta)
                    .ok_or(io::ErrorKind::InvalidInput)?
            }
        };
        Ok(self.0)
    }
}
type Decoder = laz::LasZipDecompressor<'static, BufReader<Source>>;
fn compressed(b: &[u8], start: u64, stride: usize) -> Result<Decoder> {
    let mut offset = u16le(&b[94..]) as u64;
    for _ in 0..u32le(&b[100..]).min(1024) {
        let header = bytes(0, offset, 54)?;
        if header.len() != 54 {
            break;
        }
        let len = u16le(&header[20..]) as usize;
        offset += 54;
        if u16le(&header[18..]) == 22204 && header[2..].starts_with(b"laszip encoded") {
            let vlr = laz::LazVlr::from_buffer(bytes(0, offset, len)?).map_err(|_| "Invalid LAZ codec header")?;
            if vlr.items_size() != stride as u64 {
                return Err("LAZ stride mismatch");
            }
            return laz::LasZipDecompressor::new(BufReader::with_capacity(256 << 10, Source(start)), vlr)
                .map_err(|_| "Unsupported LAZ compression");
        }
        offset += len as u64;
    }
    Err("Missing LAZ codec header")
}
struct Las {
    decoder: Option<Decoder>,
    start: u64,
    count: u64,
    stride: usize,
    rgb: Option<usize>,
    scale: XYZ,
    offset: XYZ,
}
impl Las {
    fn open() -> Result<Self> {
        let b = bytes(0, 0, 375)?;
        if b.len() < 227 || &b[..4] != b"LASF" {
            return Err("Expected LAS");
        }
        let stride = u16le(&b[105..]) as usize;
        let format = b[104] & 63;
        if format > 10 {
            return Err("Unsupported LAS point format.");
        }
        let rgb = match format {
            2 => Some(20),
            3 | 5 => Some(28),
            7 | 8 | 10 => Some(30),
            _ => None,
        };
        if stride < 12 || stride > 4096 || rgb.is_some_and(|i| i + 6 > stride) {
            return Err("Invalid LAS record");
        }
        let triple = |base: usize| std::array::from_fn(|i| f64::from_bits(u64le(&b[base + 8 * i..])));
        let count = u32le(&b[107..]) as u64;
        let count = if count == 0 && b.len() >= 375 {
            u64le(&b[247..])
        } else {
            count
        };
        Ok(Self {
            decoder: if b[104] & 128 != 0 {
                Some(compressed(&b, u32le(&b[96..]) as u64, stride)?)
            } else {
                None
            },
            start: u32le(&b[96..]) as u64,
            count,
            stride,
            rgb,
            scale: triple(131),
            offset: triple(155),
        })
    }
}
#[derive(Default)]
struct Block {
    children: [usize; 8],
    count: u32,
    offset: u64,
    buf: Vec<u8>,
}
struct Importer {
    table: Option<columns::Table>,
    pts: bool,
    las: Option<Las>,
    start: u64,
    rows: u64,
    min: XYZ,
    max: XYZ,
    unit: f64,
    phase: u8,
    cursor: u64,
    index: u64,
    total: u64,
    blocks: Vec<Block>,
}
impl Importer {
    fn new(format: u32) -> Result<Self> {
        let mut start = 0;
        let mut rows = u64::MAX;
        let las = if format == 0 || format == 7 {
            Some(Las::open()?)
        } else {
            None
        };
        let table = if format == 1 || format == 8 {
            let table = columns::Table::open(format == 8)?;
            start = table.start;
            rows = table.count;
            Some(table)
        } else {
            None
        };
        if format == 2 {
            let header = bytes(0, 0, 64)?;
            let text = std::str::from_utf8(&header).map_err(|_| "Expected ASCII input")?;
            let first = text.split_inclusive('\n').next().ok_or("Empty PTS")?;
            rows = first.trim().parse().map_err(|_| "Invalid PTS count")?;
            start = first.len() as u64;
        }
        Ok(Self {
            table,
            pts: format == 2,
            las,
            start,
            rows,
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
            unit: 1.,
            phase: 0,
            cursor: start,
            index: 0,
            total: 0,
            blocks: vec![Block::default()],
        })
    }
    fn point(&mut self, xyz: XYZ, color: Color) -> Result<()> {
        if xyz.iter().any(|v| !v.is_finite()) {
            return Err("Non-finite coordinate");
        }
        self.index += 1;
        if self.phase == 0 {
            for i in 0..3 {
                self.min[i] = self.min[i].min(xyz[i]);
                self.max[i] = self.max[i].max(xyz[i]);
            }
            return Ok(());
        }
        let coords: [u32; 3] = std::array::from_fn(|i| ((xyz[i] - self.min[i]) / self.unit).round() as u32);
        // Stable, spatially unbiased promotion across coarse levels.
        let mut seed = self.index.wrapping_mul(0x9e3779b97f4a7c15);
        seed ^= seed >> 32;
        let rank = seed % self.total;
        let mut limit = 50000u64;
        let mut id = 0;
        for level in 0..=23 {
            if rank < limit && self.blocks[id].count < 64000 {
                break;
            }
            if level == 23 {
                return Err("Too many coincident points");
            }
            let bit = |i: usize| (coords[i] >> (29 - level)) & 1;
            let child = ((bit(0) << 2) | (bit(1) << 1) | bit(2)) as usize;
            if self.blocks[id].children[child] == 0 {
                if self.phase == 2 || self.blocks.len() >= 150000 {
                    return Err("Input changed or too many spatial blocks");
                }
                self.blocks[id].children[child] = self.blocks.len();
                self.blocks.push(Block::default());
            }
            id = self.blocks[id].children[child];
            limit = limit.saturating_mul(4);
        }
        let block = &mut self.blocks[id];
        block.count += 1;
        if self.phase == 2 {
            for x in coords {
                block.buf.extend_from_slice(&x.to_le_bytes());
            }
            for c in color {
                block.buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        Ok(())
    }
    fn batch(&mut self) -> Result<bool> {
        if let Some(las) = &mut self.las {
            let n = (las.count - self.index).min((BATCH / las.stride) as u64) as usize;
            let data = if let Some(decoder) = &mut las.decoder {
                let mut raw = vec![0; n * las.stride];
                decoder
                    .decompress_many(&mut raw)
                    .map_err(|_| "LAZ decompression failed")?;
                raw
            } else {
                bytes(0, las.start + self.index * las.stride as u64, n * las.stride)?
            };
            if data.len() != n * las.stride {
                return Err("Truncated LAS");
            }
            let (scale, offset, rgb, count) = (las.scale, las.offset, las.rgb, las.count);
            for r in data.chunks_exact(las.stride) {
                let xyz = std::array::from_fn(|i| u32le(&r[4 * i..]) as i32 as f64 * scale[i] + offset[i]);
                let color = rgb.map_or([65535; 3], |base| {
                    std::array::from_fn(|i| u16le(&r[base + i * 2..]) as u16)
                });
                self.point(xyz, color)?;
            }
            return Ok(self.index == count);
        }
        if let Some(stride) = self.table.as_ref().map(|t| t.stride).filter(|n| *n != 0) {
            let n = (self.rows - self.index).min((BATCH / stride) as u64) as usize;
            let data = bytes(0, self.start + self.index * stride as u64, n * stride)?;
            if data.len() != n * stride {
                return Err("Truncated point table");
            }
            for row in data.chunks_exact(stride) {
                let (xyz, rgb) = self.table.as_ref().unwrap().binary(row);
                self.point(xyz, rgb)?;
            }
            return Ok(self.index == self.rows);
        }
        let data = bytes(0, self.cursor, BATCH)?;
        let part = if data.len() == BATCH {
            &data[..data.iter().rposition(|b| *b == 10).ok_or("Line too long")? + 1]
        } else {
            &data[..]
        };
        self.cursor += part.len() as u64;
        for line in std::str::from_utf8(part)
            .map_err(|_| "Expected UTF-8 coordinates")?
            .lines()
        {
            if self.index == self.rows {
                break;
            }
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') || line.to_ascii_lowercase().starts_with("x,") {
                continue;
            }
            if let Some(table) = &self.table {
                let (xyz, rgb) = table.ascii(line)?;
                self.point(xyz, rgb)?;
                continue;
            }
            let mut v = [0.; 7];
            let mut len = 0;
            for part in line
                .split(|c: char| c.is_ascii_whitespace() || c == ',' || c == ';')
                .filter(|v| !v.is_empty())
                .take(7)
            {
                v[len] = part.parse::<f64>().map_err(|_| "Invalid coordinate column")?;
                len += 1;
            }
            if len < 3 {
                return Err("Expected x y z [r g b]");
            }
            let color = if len >= 6 {
                let base = if self.pts && len == 7 { 4 } else { 3 };
                std::array::from_fn(|i| v[base + i].clamp(0., 255.) as u16 * 257)
            } else {
                [65535; 3]
            };
            self.point([v[0], v[1], v[2]], color)?;
        }
        if self.index == self.rows {
            return Ok(true);
        }
        if data.len() < BATCH && self.rows != u64::MAX {
            return Err("Truncated point list");
        }
        Ok(data.len() < BATCH)
    }
    fn hierarchy(&mut self) -> Result<()> {
        let mut records = vec![];
        let mut q = VecDeque::from([(0, 0)]);
        let mut depth = 0;
        let mut offset = 0u64;
        while let Some((id, d)) = q.pop_front() {
            depth = depth.max(d);
            let n = &mut self.blocks[id];
            let mut mask = 0;
            for (i, &child) in n.children.iter().enumerate() {
                if child != 0 {
                    mask |= 1 << i;
                    q.push_back((child, d + 1));
                }
            }
            n.offset = offset;
            let size = n.count as u64 * 18;
            records.extend([u8::from(mask == 0), mask]);
            records.extend(n.count.to_le_bytes());
            records.extend(offset.to_le_bytes());
            records.extend(size.to_le_bytes());
            offset += size;
            n.count = 0;
        }
        let side = self.unit * (1u32 << 30) as f64;
        let metadata = json!({"version":"2.0","encoding":"DEFAULT","name":"Imported","description":"","projection":"","points":self.total,
 "offset":self.min,"scale":[self.unit,self.unit,self.unit],"spacing":side/128.,
 "boundingBox":{"min":self.min,"max":self.min.map(|x|x+side)},
 "hierarchy":{"firstChunkSize":records.len(),"stepSize":depth+1,"depth":depth},
 "attributes":[{"name":"position","type":"int32","size":12,"numElements":3,"elementSize":4,"min":self.min,"max":self.max},
 {"name":"rgb","type":"uint16","size":6,"numElements":3,"elementSize":2,"min":[0,0,0],"max":[65535,65535,65535]}]});
        emit(0, 0, metadata.to_string().as_bytes())?;
        emit(1, 0, &records)
    }
    fn finish_batch(&mut self, done: bool) -> Result<i32> {
        if self.phase == 2 {
            for b in &mut self.blocks {
                if !b.buf.is_empty() {
                    emit(2, b.offset, &b.buf)?;
                    b.offset += b.buf.len() as u64;
                    b.buf.clear();
                }
            }
        }
        status(&format!(
            "Indexing · pass {} of 3 · {} points",
            self.phase + 1,
            self.index
        ));
        if !done {
            return Ok(1);
        }
        if self.index == 0 {
            return Err("No points in input");
        }
        if self.phase == 0 {
            self.total = self.index;
            self.unit = (0..3).map(|i| self.max[i] - self.min[i]).fold(1e-8, f64::max) / ((1u32 << 30) - 1) as f64;
        } else if self.index != self.total {
            return Err("Point count changed during import");
        } else if self.phase == 1 {
            self.hierarchy()?
        } else {
            return Ok(0);
        }
        if self.las.as_ref().is_some_and(|l| l.decoder.is_some()) {
            self.las = Some(Las::open()?);
        }
        self.phase += 1;
        self.index = 0;
        self.cursor = self.start;
        Ok(1)
    }
}
// Keep borrowed scan iterators alive across bounded worker calls. Each poll
// consumes one batch and yields control back to the host for cancellation.
use std::{
    future::{poll_fn, Future},
    pin::Pin,
    task::{Context, Poll, Waker},
};
async fn pause() {
    let mut first = true;
    poll_fn(|_| {
        if std::mem::take(&mut first) {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await
}
async fn run(format: u32) -> Result<()> {
    let mut importer = Importer::new(format)?;
    if format == 9 {
        for _ in 0..3 {
            let mut file = e57::E57Reader::new(BufReader::with_capacity(256 << 10, Source(0)))
                .map_err(|_| "Invalid E57 header")?;
            let mut batch = 0;
            for scan in file.pointclouds() {
                let points = file.pointcloud_simple(&scan).map_err(|_| "Unsupported E57 scan")?;
                for p in points {
                    let p = p.map_err(|_| "Failed to decode E57 point")?;
                    if let e57::CartesianCoordinate::Valid { x, y, z } = p.cartesian {
                        let rgb = p
                            .color
                            .map_or([65535; 3], |c| [c.red, c.green, c.blue].map(|v| (v * 65535.) as u16));
                        importer.point([x, y, z], rgb)?;
                    }
                    batch += 1;
                    if batch >= 16000 {
                        importer.finish_batch(false)?;
                        batch = 0;
                        pause().await
                    }
                }
            }
            importer.finish_batch(true)?;
            pause().await;
        }
    } else {
        loop {
            let done = importer.batch()?;
            if importer.finish_batch(done)? == 0 {
                break;
            }
            pause().await;
        }
    }
    Ok(())
}
type Task = Pin<Box<dyn Future<Output = Result<()>>>>;
thread_local! {static IMPORT:RefCell<Option<Task>>=const{RefCell::new(None)};}
#[no_mangle]
pub extern "C" fn convert(format: u32) -> i32 {
    IMPORT.with_borrow_mut(|state| {
        let task = state.get_or_insert_with(|| Box::pin(run(format)));
        match task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Pending => 1,
            Poll::Ready(result) => {
                *state = None;
                if let Err(e) = result {
                    status(e);
                    -1
                } else {
                    0
                }
            }
        }
    })
}
