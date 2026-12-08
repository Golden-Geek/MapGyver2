//! Narrow adapter for the libomt.h ABI in the upstream v1.0.0.19 SDK.
use golden_video::image::ImageData;
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor};
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library};
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const VIDEO: i32 = 2;
const BGRA: i32 = i32::from_le_bytes(*b"BGRA");
const BGRX: i32 = i32::from_le_bytes(*b"BGRX");
const ALPHA: i32 = 2;
const PREMULTIPLIED: i32 = 4;
const INTERLACED: i32 = 1;

#[repr(C)]
struct MediaFrame {
    kind: i32,
    timestamp: i64,
    codec: i32,
    width: i32,
    height: i32,
    stride: i32,
    flags: i32,
    rate_n: i32,
    rate_d: i32,
    aspect: f32,
    color_space: i32,
    sample_rate: i32,
    channels: i32,
    samples_per_channel: i32,
    data: *mut c_void,
    data_length: i32,
    compressed_data: *mut c_void,
    compressed_length: i32,
    frame_metadata: *mut c_void,
    frame_metadata_length: i32,
}

type Handle = *mut c_void;
type Destroy = unsafe extern "C" fn(Handle);

struct Api {
    // Successful libraries stay loaded because the SDK owns process-wide discovery threads.
    _omt: Library,
    _vmx: Library,
    addresses: unsafe extern "C" fn(*mut i32) -> *const *const c_char,
    receive_create: unsafe extern "C" fn(*const c_char, i32, i32, i32) -> Handle,
    receive_destroy: Destroy,
    receive: unsafe extern "C" fn(Handle, i32, i32) -> *const MediaFrame,
    #[cfg(feature = "native-video")]
    send_create: unsafe extern "C" fn(*const c_char, i32) -> Handle,
    #[cfg(feature = "native-video")]
    send_destroy: Destroy,
    #[cfg(feature = "native-video")]
    send_address: unsafe extern "C" fn(Handle, *mut c_char, i32) -> i32,
    #[cfg(feature = "native-video")]
    send_connections: unsafe extern "C" fn(Handle) -> i32,
    #[cfg(feature = "native-video")]
    send: unsafe extern "C" fn(Handle, *mut MediaFrame) -> i32,
}

impl Api {
    fn get() -> Result<&'static Self, String> {
        static API: OnceLock<Api> = OnceLock::new();
        static LOAD: Mutex<()> = Mutex::new(());
        if let Some(api) = API.get() {
            return Ok(api);
        }
        let _load = LOAD.lock().unwrap();
        if let Some(api) = API.get() {
            return Ok(api);
        }
        let dir = match std::env::var_os("MAPGYVER_OMT_RUNTIME_DIR") {
            Some(dir) => {
                let dir = PathBuf::from(dir);
                if !dir.is_absolute() {
                    return Err("MAPGYVER_OMT_RUNTIME_DIR must be an absolute path".into());
                }
                dir
            }
            None => std::env::current_exe()
                .map_err(|error| error.to_string())?
                .parent()
                .ok_or("no directory for the MapGyver executable")?
                .join("omt"),
        };
        let load = |name| {
            let path = dir.join(name);
            // Do not probe cwd or PATH for the SDK. Resolve its dependencies from this
            // trusted directory or Windows' default safe DLL directories.
            unsafe {
                Library::load_with_flags(
                    &path,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                )
            }
            .map_err(|error| {
                format!(
                    "OMT runtime unavailable ({path:?}): {error}. Install the OMT SDK or set MAPGYVER_OMT_RUNTIME_DIR."
                )
            })
        };
        let vmx = load("libvmx.dll")?;
        let omt = load("libomt.dll")?;
        macro_rules! symbol {
            ($name:literal) => {{
                // Export signatures follow the release's C header, not the managed types.
                *unsafe { omt.get(concat!($name, "\0").as_bytes()) }
                    .map_err(|error| format!("OMT SDK export {}: {error}", $name))?
            }};
        }
        let _ = API.set(Self {
            addresses: symbol!("omt_discovery_getaddresses"),
            receive_create: symbol!("omt_receive_create"),
            receive_destroy: symbol!("omt_receive_destroy"),
            receive: symbol!("omt_receive"),
            #[cfg(feature = "native-video")]
            send_create: symbol!("omt_send_create"),
            #[cfg(feature = "native-video")]
            send_destroy: symbol!("omt_send_destroy"),
            #[cfg(feature = "native-video")]
            send_address: symbol!("omt_send_getaddress"),
            #[cfg(feature = "native-video")]
            send_connections: symbol!("omt_send_connections"),
            #[cfg(feature = "native-video")]
            send: symbol!("omt_send"),
            _omt: omt,
            _vmx: vmx,
        });
        Ok(API.get().expect("OMT API was installed"))
    }
}

pub(crate) fn discovery() -> Result<Vec<String>, String> {
    static DISCOVERY: Mutex<()> = Mutex::new(());
    let api = Api::get()?;
    let _snapshot = DISCOVERY.lock().unwrap();
    let mut count = 0;
    // The returned array is borrowed from the SDK until the next discovery call.
    let addresses = unsafe { (api.addresses)(&mut count) };
    if addresses.is_null() || count <= 0 {
        return Ok(Vec::new());
    }
    let names = unsafe { std::slice::from_raw_parts(addresses, count.min(64) as usize) };
    Ok(names
        .iter()
        .filter(|&&name| !name.is_null())
        .filter_map(|&name| unsafe { CStr::from_ptr(name) }.to_str().ok())
        .filter(|name| super::valid_address(name))
        .map(str::to_owned)
        .collect())
}

pub(crate) struct Receiver {
    api: &'static Api,
    handle: NonNull<c_void>,
}

impl Receiver {
    pub fn connect(address: &str) -> Result<Self, String> {
        let api = Api::get()?;
        let address = CString::new(address).map_err(|_| "invalid OMT address")?;
        // Request BGRA even for opaque streams, subscribe to video only.
        let handle = unsafe { (api.receive_create)(address.as_ptr(), VIDEO, 2, 0) };
        let handle = NonNull::new(handle).ok_or("OMT could not create a receiver")?;
        Ok(Self { api, handle })
    }

    pub fn capture(&mut self, timeout: Duration) -> Result<Option<ImageData>, String> {
        let wait_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        // The frame and its row data remain owned by this receiver until the next capture.
        let frame = unsafe { (self.api.receive)(self.handle.as_ptr(), VIDEO, wait_ms).as_ref() };
        let Some(frame) = frame else { return Ok(None) };
        if frame.kind != VIDEO || frame.flags & INTERLACED != 0 {
            return Ok(None);
        }
        let alpha_mode = match frame.codec {
            BGRA if frame.flags & ALPHA != 0 && frame.flags & PREMULTIPLIED != 0 => AlphaMode::Premultiplied,
            BGRA if frame.flags & ALPHA != 0 => AlphaMode::Straight,
            BGRA | BGRX => AlphaMode::Opaque,
            _ => return Err("OMT returned an unexpected pixel format".into()),
        };
        let extent = Extent2D::new(frame.width.max(0) as u32, frame.height.max(0) as u32)
            .map_err(|_| "OMT returned an empty image")?;
        let row_bytes = extent.width() as usize * 4;
        let height = extent.height() as usize;
        let stride = usize::try_from(frame.stride).map_err(|_| "OMT returned a negative row stride")?;
        if extent.width() > 8192
            || extent.height() > 8192
            || row_bytes * height > 128 * 1024 * 1024
            || stride < row_bytes
            || stride
                .checked_mul(height - 1)
                .and_then(|offset| offset.checked_add(row_bytes))
                .is_none_or(|required| frame.data_length < 0 || required > frame.data_length as usize)
            || frame.data.is_null()
        {
            return Err("OMT returned invalid or oversized image bounds".into());
        }
        let mut pixels = Vec::with_capacity(row_bytes * height);
        for row in 0..height {
            // The SDK guarantees this many valid bytes and no capture can replace them here.
            let start = unsafe { frame.data.cast::<u8>().add(row * stride) };
            pixels.extend_from_slice(unsafe { std::slice::from_raw_parts(start, row_bytes) });
        }
        ImageData::new(
            TextureDescriptor {
                extent,
                format: if alpha_mode == AlphaMode::Opaque {
                    PixelFormat::Bgrx8Unorm
                } else {
                    PixelFormat::Bgra8Unorm
                },
                color_encoding: ColorEncoding::Srgb,
                alpha_mode,
            },
            pixels,
        )
        .map(Some)
        .map_err(|error| error.to_string())
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        unsafe { (self.api.receive_destroy)(self.handle.as_ptr()) };
    }
}

#[cfg(feature = "native-video")]
use std::collections::BTreeMap;

#[cfg(feature = "native-video")]
static ACTIVE_SENDERS: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

#[cfg(feature = "native-video")]
pub(crate) fn active_sender_names() -> Vec<String> {
    ACTIVE_SENDERS.lock().unwrap().keys().cloned().collect()
}

#[cfg(feature = "native-video")]
pub(crate) struct Sender {
    api: &'static Api,
    handle: NonNull<c_void>,
    address: String,
}

#[cfg(feature = "native-video")]
impl Sender {
    pub fn new(name: &str) -> Result<Self, String> {
        let api = Api::get()?;
        let name = CString::new(name).map_err(|_| "invalid OMT sender name")?;
        let handle = unsafe { (api.send_create)(name.as_ptr(), 0) };
        let handle = NonNull::new(handle).ok_or("OMT could not create a sender")?;
        let mut sender = Self {
            api,
            handle,
            address: String::new(),
        };
        let mut buffer = [0u8; 1024];
        let length = unsafe { (api.send_address)(handle.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len() as i32) };
        let bytes = buffer.get(..length.max(0) as usize).unwrap_or_default();
        let name = CStr::from_bytes_with_nul(bytes)
            .ok()
            .and_then(|value| value.to_str().ok())
            .filter(|value| super::valid_address(value))
            .ok_or("OMT sender has no discovery address")?;
        sender.address = name.into();
        *ACTIVE_SENDERS
            .lock()
            .unwrap()
            .entry(sender.address.clone())
            .or_default() += 1;
        Ok(sender)
    }

    pub fn send(
        &mut self,
        extent: Extent2D,
        rate: golden_time::RationalRate,
        age: Duration,
        pixels: &mut [u8],
    ) -> Result<bool, String> {
        // Avoid encoding when nobody is subscribed. Zero bytes accepted is normal if the
        // final subscriber drops while the frame is being sent.
        if unsafe { (self.api.send_connections)(self.handle.as_ptr()) } <= 0 {
            return Ok(false);
        }
        let stride = extent.width() as i32 * 4;
        let height = extent.height() as i32;
        if pixels.len() != (stride as usize) * (height as usize) {
            return Err("OMT output readback did not match its bound extent".into());
        }
        // Zero every optional field per the SDK. Golden readback has already composited
        // alpha against black, so leave the alpha flag off and send this as opaque.
        let mut frame: MediaFrame = unsafe { std::mem::zeroed() };
        frame.kind = VIDEO;
        frame.timestamp = (age.as_nanos() / 100).min(i64::MAX as u128) as i64;
        frame.codec = BGRA;
        frame.width = extent.width() as i32;
        frame.height = height;
        frame.stride = stride;
        frame.rate_n = i32::try_from(rate.numerator()).map_err(|_| "OMT frame rate is out of range")?;
        frame.rate_d = i32::try_from(rate.denominator()).map_err(|_| "OMT frame rate is out of range")?;
        frame.aspect = frame.width as f32 / frame.height as f32;
        frame.data = pixels.as_mut_ptr().cast();
        frame.data_length = pixels.len() as i32;
        let sent = unsafe { (self.api.send)(self.handle.as_ptr(), &mut frame) };
        if sent <= 0 && unsafe { (self.api.send_connections)(self.handle.as_ptr()) } > 0 {
            return Err("OMT SDK did not accept the video frame".into());
        }
        Ok(sent > 0)
    }
}

#[cfg(feature = "native-video")]
impl Drop for Sender {
    fn drop(&mut self) {
        unsafe { (self.api.send_destroy)(self.handle.as_ptr()) };
        let mut active = ACTIVE_SENDERS.lock().unwrap();
        if let Some(count) = active.get_mut(&self.address) {
            *count -= 1;
            if *count == 0 {
                active.remove(&self.address);
            }
        }
    }
}
