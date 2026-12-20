//! One isolated decoder per active scene. Only the newest camera request is queued.
use super::*;
use golden_io::RevisionGuard;
use golden_video::image::ImageData;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        Condvar,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use wasmtime::{Caller, Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc};

pub(super) fn compile(bytes: &[u8]) -> Result<Module, String> {
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).map_err(|e| e.to_string())?;
    Module::from_binary(&engine, bytes).map_err(|e| e.to_string())
}
#[derive(Clone, PartialEq)]
struct Request {
    path: String,
    inputs: Vec<f32>,
}
#[derive(Default)]
struct Queue {
    next: Option<Request>,
    closed: bool,
}
type Mailbox = Arc<(Mutex<Queue>, Condvar)>;
pub(super) struct Worker {
    mailbox: Mailbox,
    last: Mutex<Option<Request>>,
}
impl Worker {
    pub(super) fn request(&self, path: &str, inputs: Vec<f32>) {
        let request = Request {
            path: path.to_owned(),
            inputs,
        };
        let mut last = self.last.lock().unwrap();
        if last.as_ref() == Some(&request) {
            return;
        }
        *last = Some(request.clone());
        self.mailbox.0.lock().unwrap().next = Some(request);
        self.mailbox.1.notify_one();
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.mailbox.0.lock().unwrap().closed = true;
        self.mailbox.1.notify_one();
    }
}
struct Cache {
    outputs: Vec<File>,
    remaining: u64,
}
fn write(mut caller: Caller<'_, Data>, index: u32, offset: u64, src: u32, len: u32) -> i32 {
    let Some(memory) = caller.get_export("memory").and_then(|v| v.into_memory()) else {
        return -1;
    };
    let (bytes, data) = memory.data_and_store_mut(&mut caller);
    let Some(cache) = &mut data.cache else { return -1 };
    let Some(file) = cache.outputs.get_mut(index as usize) else {
        return -1;
    };
    let len = len as usize;
    if !data.guard.is_current()
        || data.reads == 0
        || len > data.remaining
        || len as u64 > cache.remaining
        || offset.saturating_add(len as u64) > 128 << 30
    {
        return -1;
    }
    data.reads -= 1;
    data.remaining -= len;
    cache.remaining -= len as u64;
    let Some(buf) = bytes.get(src as usize..src as usize + len) else {
        return -1;
    };
    if file
        .seek(SeekFrom::Start(offset))
        .and_then(|_| file.write_all(buf))
        .is_ok()
    {
        len as i32
    } else {
        -1
    }
}
struct Data {
    cache: Option<Cache>,
    guard: RevisionGuard,
    limits: StoreLimits,
    files: Vec<File>,
    inputs: Vec<f32>,
    remaining: usize,
    reads: usize,
    message: String,
}
fn read(mut caller: Caller<'_, Data>, index: u32, offset: u64, dst: u32, len: u32) -> i32 {
    let Some(memory) = caller.get_export("memory").and_then(|v| v.into_memory()) else {
        return -1;
    };
    let (bytes, data) = memory.data_and_store_mut(&mut caller);
    let Some(file) = data.files.get_mut(index as usize) else {
        return -1;
    };
    let len = len as usize;
    if !data.guard.is_current() || len > data.remaining || data.reads == 0 || offset > i64::MAX as u64 {
        return -1;
    }
    data.reads -= 1;
    data.remaining -= len;
    let Some(buf) = bytes.get_mut(dst as usize..dst as usize + len) else {
        return -1;
    };
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read(buf))
        .map_or(-1, |n| n as i32)
}
fn report(mut caller: Caller<'_, Data>, ptr: u32, len: u32) {
    if len > 1024 {
        return;
    }
    if let Some(memory) = caller.get_export("memory").and_then(|v| v.into_memory()) {
        let (bytes, data) = memory.data_and_store_mut(&mut caller);
        if let Some(s) = bytes.get(ptr as usize..ptr as usize + len as usize) {
            data.message = String::from_utf8_lossy(s).into_owned()
        }
    }
}
struct Guest {
    store: Store<Data>,
    memory: Memory,
    convert: Option<TypedFunc<u32, i32>>,
    update: TypedFunc<(), i32>,
    count: TypedFunc<(), u32>,
    birth: Option<TypedFunc<(), u32>>,
    draft: TypedFunc<(), u32>,
    draft_count: TypedFunc<(), u32>,
}
macro_rules! checked {
    ($value:expr) => {
        $value.map_err(|e| format!("{e:#}"))?
    };
}
impl Guest {
    fn open(module: &Module, guard: RevisionGuard, files: Vec<File>) -> Result<Self, String> {
        let mut linker = Linker::new(module.engine());
        checked!(linker.func_wrap("scene", "read", read));
        checked!(linker.func_wrap("scene", "seconds", seconds));
        checked!(linker.func_wrap("scene", "write", write));
        checked!(linker.func_wrap("scene", "report", report));
        checked!(linker.func_wrap("scene", "input", |caller: Caller<'_, Data>, i: u32| {
            caller.data().inputs.get(i as usize).copied().unwrap_or_default()
        }));
        let limits = StoreLimitsBuilder::new()
            .memory_size(384 << 20)
            .table_elements(16384)
            .instances(1)
            .tables(2)
            .memories(1)
            .build();
        let mut store = Store::new(
            module.engine(),
            Data {
                cache: None,
                guard,
                limits,
                files,
                inputs: vec![],
                remaining: 0,
                reads: 0,
                message: String::new(),
            },
        );
        store.limiter(|data| &mut data.limits);
        checked!(store.set_fuel(10_000_000));
        let instance = checked!(linker.instantiate(&mut store, module));
        Ok(Self {
            memory: instance
                .get_memory(&mut store, "memory")
                .ok_or("Missing scene memory")?,
            convert: instance.get_typed_func(&mut store, "convert").ok(),
            update: checked!(instance.get_typed_func(&mut store, "update")),
            count: checked!(instance.get_typed_func(&mut store, "count")),
            birth: instance.get_typed_func(&mut store, "birth").ok(),
            draft: checked!(instance.get_typed_func(&mut store, "draft")),
            draft_count: checked!(instance.get_typed_func(&mut store, "draft_count")),
            store,
        })
    }
    fn import(&mut self, job: Import<'_>) -> Result<(), String> {
        use sha2::{Digest, Sha256};
        let Import {
            path,
            format,
            count,
            key,
            status,
            queue,
        } = job;
        let source = checked!(self.store.data().files[0].metadata());
        let cache = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .ok_or("Missing cache directory")?
            .join("MapGyver")
            .join("SceneCache");
        checked!(std::fs::create_dir_all(&cache));
        let identity = format!(
            "{key}/{format}/{count}/{path}/{}/{:?}",
            source.len(),
            checked!(source.modified())
        );
        let dest = cache.join(format!("{:x}", Sha256::digest(identity)));
        let output = |dir: &Path, i: usize| dir.join(format!("{i}.bin"));
        if !dest.is_dir() {
            let convert = self.convert.as_ref().ok_or("Missing scene importer")?;
            let tmp = checked!(tempfile::tempdir_in(&cache));
            let mut outputs = Vec::new();
            for i in 0..count {
                outputs.push(checked!(File::create_new(output(tmp.path(), i))))
            }
            self.store.data_mut().cache = Some(Cache {
                outputs,
                remaining: source.len().saturating_mul(8).clamp(16 << 20, 128 << 30),
            });
            let mut done = false;
            for _ in 0..(source.len() / (1 << 16) + 64).min(100000) {
                {
                    let q = queue.0.lock().unwrap();
                    if !self.store.data().guard.is_current()
                        || q.closed
                        || q.next.as_ref().is_some_and(|r| r.path != path)
                    {
                        return Err("Import cancelled".into());
                    }
                }
                let data = self.store.data_mut();
                data.remaining = 128 << 20;
                data.reads = 65536;
                checked!(self.store.set_fuel(4_000_000_000));
                let result = checked!(convert.call(&mut self.store, format));
                let msg = self.store.data().message.clone();
                if result < 0 {
                    return Err(msg);
                }
                status.lock().unwrap().message = msg;
                if result == 0 {
                    done = true;
                    break;
                }
            }
            self.store.data_mut().cache = None;
            if !done {
                return Err("Import budget exhausted".into());
            }
            if let Err(e) = std::fs::rename(tmp.path(), &dest)
                && !dest.is_dir()
            {
                return Err(e.to_string());
            }
        }
        let files = &mut self.store.data_mut().files;
        files.clear();
        for i in 0..count {
            files.push(checked!(File::open(output(&dest, i))))
        }
        Ok(())
    }
    fn frame(
        &mut self,
        inputs: Vec<f32>,
        capacity: u32,
        descriptor: TextureDescriptor,
        image: &ImageStream,
        status: &Mutex<Status>,
    ) -> Result<(), String> {
        let data = self.store.data_mut();
        data.inputs = inputs;
        data.remaining = 256 << 20;
        data.reads = 8192;
        checked!(self.store.set_fuel(4_000_000_000));
        let ptr = checked!(self.update.call(&mut self.store, ()));
        if ptr == -1 {
            return Ok(());
        }
        if ptr < 0 {
            return Err(self.store.data().message.clone());
        }
        let count = checked!(self.count.call(&mut self.store, ()));
        if count > capacity {
            return Err("Sprite capacity exceeded".into());
        }
        let mut bytes = vec![0; descriptor.extent.height() as usize * 1024 * 16];
        checked!(
            self.memory
                .read(&self.store, ptr as usize, &mut bytes[..count as usize * 16])
        );
        if let Some(birth) = &self.birth {
            let start = checked!(birth.call(&mut self.store, ())) as usize;
            let at = capacity.div_ceil(1024) as usize * 1024 * 16;
            checked!(
                self.memory
                    .read(&self.store, start, &mut bytes[at..at + count as usize * 4])
            );
        }
        let draft_at = bytes.len() - DRAFT_ROWS as usize * 1024 * 16;
        let draft: Option<Vec<[f32; 4]>> = {
            let n = checked!(self.draft_count.call(&mut self.store, ())).min(DRAFT_COUNT);
            let start = checked!(self.draft.call(&mut self.store, ())) as usize;
            let slice = self
                .memory
                .data(&self.store)
                .get(start..start + n as usize * 16)
                .ok_or("Invalid scene draft")?;
            bytes[draft_at..draft_at + slice.len()].copy_from_slice(slice);
            if status.lock().unwrap().draft.is_empty() {
                Some(
                    slice
                        .chunks_exact(16)
                        .map(|p| std::array::from_fn(|i| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())))
                        .collect(),
                )
            } else {
                None
            }
        };
        if !self.store.data().guard.is_current() {
            return Err("Retired scene".into());
        }
        checked!(image.publish(Some(checked!(ImageData::new(descriptor, bytes)))));
        let mut s = status.lock().unwrap();
        s.count = count as usize;
        s.message = self.store.data().message.clone();
        if let Some(draft) = draft {
            s.bounds = std::array::from_fn(|i| draft.iter().map(|p: &[f32; 4]| p[i].abs() * 2.).fold(0., f32::max));
            s.draft = draft;
        }
        Ok(())
    }
}
struct Import<'a> {
    path: &'a str,
    format: u32,
    count: usize,
    key: &'a str,
    status: &'a Mutex<Status>,
    queue: &'a Mailbox,
}
fn files(path: &str, siblings: &[String]) -> Result<Vec<File>, String> {
    let input = Path::new(path);
    if !input.is_absolute() || path.starts_with(r"\\") || path.starts_with("//") {
        return Err("Choose an absolute local file".into());
    }
    let primary = checked!(input.canonicalize());
    let parent = primary.parent().ok_or("Expected a file")?;
    let mut files = vec![];
    for p in std::iter::once(primary.clone()).chain(siblings.iter().map(|name| parent.join(name))) {
        if checked!(p.canonicalize()).parent() != Some(parent) || !p.is_file() {
            return Err("Invalid scene file".into());
        }
        files.push(checked!(File::open(p)));
    }
    Ok(files)
}
pub(super) fn start(
    program: &Program,
    guard: RevisionGuard,
    descriptor: TextureDescriptor,
    image: ImageStream,
    status: Arc<Mutex<Status>>,
) -> Result<Worker, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let module = program.module.clone();
    let siblings = program.spec.siblings.clone();
    let imports = program.spec.imports.clone();
    let key = program.cache_key.clone();
    let capacity = program.spec.capacity;
    let file = program.spec.bindings.contains_key("file");
    let mailbox: Mailbox = Default::default();
    let queue = mailbox.clone();
    checked!(
        std::thread::Builder::new()
            .name("sprite-decoder".into())
            .spawn(move || {
                let mut guest: Option<(String, Guest)> = None;
                while guard.is_current() {
                    let request = {
                        let q = queue.0.lock().unwrap();
                        let (mut q, _) = queue
                            .1
                            .wait_timeout_while(q, Duration::from_millis(300), |q| !q.closed && q.next.is_none())
                            .unwrap();
                        if q.closed {
                            break;
                        }
                        let Some(request) = q.next.take() else { continue };
                        request
                    };
                    let mut changed = false;
                    let result = (|| {
                        if guest.as_ref().is_none_or(|(p, _)| p != &request.path) {
                            guest = None;
                            changed = true;
                            let _ = image.publish(None);
                            {
                                let mut s = status.lock().unwrap();
                                s.message = "Loading geometry…".into();
                                s.count = 0;
                                s.draft.clear();
                                s.failure = false;
                            }
                            let ext = Path::new(&request.path)
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default();
                            let format = imports.iter().position(|v| v.eq_ignore_ascii_case(ext));
                            let handles = if file {
                                files(&request.path, if format.is_some() { &[] } else { &siblings })?
                            } else {
                                vec![]
                            };
                            let mut decoder = Guest::open(&module, guard.clone(), handles)?;
                            if let Some(format) = format {
                                decoder.import(Import {
                                    path: &request.path,
                                    format: format as u32,
                                    count: 1 + siblings.len(),
                                    key: &key,
                                    status: &status,
                                    queue: &queue,
                                })?
                            }
                            guest = Some((request.path, decoder));
                        }
                        guest
                            .as_mut()
                            .unwrap()
                            .1
                            .frame(request.inputs, capacity, descriptor, &image, &status)
                    })();
                    let mut s = status.lock().unwrap();
                    if let Err(e) = result {
                        guest = None;
                        s.message = e;
                        s.failure = true;
                        s.count = 0;
                        s.draft.clear();
                        let _ = image.publish(None);
                    }
                    if changed || guest.is_none() {
                        s.revision = NEXT.fetch_add(1, Ordering::Relaxed);
                    }
                }
                let _ = image.publish(None);
            })
    );
    Ok(Worker {
        mailbox,
        last: Mutex::default(),
    })
}
