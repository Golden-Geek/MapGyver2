//! Windows Kinect 2.0 COM ABI (Kinect.h, v2.0_1409). Only the used prefixes are
//! declared. Source and reader interfaces for these four streams share the indicated slots.
use super::{KinectMode, pixels::Samples};
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::{collections::HashMap, ffi::c_void, marker::PhantomData, ptr, time::Instant};
use windows::{
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    core::{HRESULT, IUnknown, IUnknown_Vtbl, Interface},
};

// AcquireLatestFrame returns E_PENDING until a new frame is available.
const E_PENDING: HRESULT = HRESULT(0x8000000A_u32 as i32);

type Raw = *mut c_void;
type GetObject = unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT;
type Action = unsafe extern "system" fn(Raw) -> HRESULT;

#[repr(C)]
struct SensorTable {
    unknown: IUnknown_Vtbl,
    availability_events: [usize; 3],
    open: Action,
    close: Action,
    is_open_and_available: [usize; 2],
    color: GetObject,
    depth: GetObject,
    body: usize,
    body_index: GetObject,
    infrared: GetObject,
}

#[repr(C)]
struct SourceTable {
    unknown: IUnknown_Vtbl,
    capture_events_and_active: [usize; 4],
    open_reader: GetObject,
}

#[repr(C)]
struct ReaderTable {
    unknown: IUnknown_Vtbl,
    frame_events: [usize; 3],
    acquire_latest: GetObject,
}

#[repr(C)]
struct ColorTable {
    unknown: IUnknown_Vtbl,
    format_description_and_raw_data: [usize; 4],
    copy_converted: unsafe extern "system" fn(Raw, u32, *mut u8, i32) -> HRESULT,
}

#[repr(C)]
struct SampleTable {
    unknown: IUnknown_Vtbl,
    copy: unsafe extern "system" fn(Raw, u32, Raw) -> HRESULT,
}

struct Object<V>(IUnknown, PhantomData<V>);

impl<V> Object<V> {
    // The caller selects V from the SDK method's declared output interface.
    unsafe fn receive(call: impl FnOnce(*mut Raw) -> HRESULT) -> windows::core::Result<Self> {
        let mut raw = ptr::null_mut();
        call(&mut raw).ok()?;
        if raw.is_null() {
            return Err(windows::Win32::Foundation::E_POINTER.into());
        }
        Ok(Self(unsafe { IUnknown::from_raw(raw) }, PhantomData))
    }

    fn raw(&self) -> Raw {
        self.0.as_raw()
    }

    fn table(&self) -> &V {
        // Every Kinect interface starts with a pointer to its immutable COM vtable.
        unsafe { &**self.raw().cast::<*const V>() }
    }

    unsafe fn get<T>(&self, method: GetObject) -> windows::core::Result<Object<T>> {
        unsafe { Object::receive(|out| method(self.raw(), out)) }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(super) struct Sensor {
    readers: HashMap<KinectMode, Reader>,
    sensor: Object<SensorTable>,
    // Field order keeps the DLL and COM apartment alive through all interface releases.
    _runtime: Library,
    _apartment: Apartment,
}

impl Sensor {
    pub fn open() -> Result<Self, String> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|e| e.to_string())?;
        let apartment = Apartment;
        let runtime = unsafe { Library::load_with_flags("Kinect20.dll", LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|e| format!("Install Kinect for Windows Runtime 2.0 ({e})"))?;
        type DefaultSensor = unsafe extern "system" fn(*mut Raw) -> HRESULT;
        let default_sensor =
            unsafe { runtime.get::<DefaultSensor>(b"GetDefaultKinectSensor\0") }.map_err(|e| e.to_string())?;
        let sensor: Object<SensorTable> =
            unsafe { Object::receive(|out| default_sensor(out)) }.map_err(|e| e.to_string())?;
        unsafe { (sensor.table().open)(sensor.raw()) }
            .ok()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            readers: HashMap::new(),
            sensor,
            _runtime: runtime,
            _apartment: apartment,
        })
    }

    pub fn reset_reader(&mut self, mode: KinectMode) {
        self.readers.remove(&mode);
    }

    pub fn latest_frame(&self, mode: KinectMode) -> Option<(&Samples, Instant)> {
        let reader = self.readers.get(&mode)?;
        Some((&reader.buffer, reader.captured_at?))
    }

    pub fn frame(&mut self, mode: KinectMode) -> windows::core::Result<Option<&Samples>> {
        let reader = match self.readers.entry(mode) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let table = self.sensor.table();
                let source: Object<SourceTable> = unsafe {
                    self.sensor.get(match mode {
                        KinectMode::Rgb => table.color,
                        KinectMode::Depth => table.depth,
                        KinectMode::Ir => table.infrared,
                        KinectMode::UserMasks => table.body_index,
                    })?
                };
                entry.insert(Reader {
                    interface: unsafe { source.get(source.table().open_reader)? },
                    buffer: Samples::new(mode),
                    captured_at: None,
                })
            }
        };
        match reader.read() {
            Ok(()) => {
                reader.captured_at = Some(Instant::now());
                Ok(Some(&reader.buffer))
            }
            Err(error) if error.code() == E_PENDING => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl Drop for Sensor {
    fn drop(&mut self) {
        self.readers.clear();
        let _ = unsafe { (self.sensor.table().close)(self.sensor.raw()) };
    }
}

struct Reader {
    interface: Object<ReaderTable>,
    buffer: Samples,
    captured_at: Option<Instant>,
}

impl Reader {
    fn read(&mut self) -> windows::core::Result<()> {
        let latest = self.interface.table().acquire_latest;
        match &mut self.buffer {
            Samples::Rgb(bytes) => {
                let frame: Object<ColorTable> = unsafe { self.interface.get(latest)? };
                self.captured_at = None; // A failed copy may have partially overwritten the buffer.
                // ColorImageFormat_Rgba takes a byte capacity.
                unsafe { (frame.table().copy_converted)(frame.raw(), bytes.len() as u32, bytes.as_mut_ptr(), 1) }.ok()
            }
            samples => {
                // CopyFrameDataToArray takes an element count (UINT16 for depth/IR, BYTE for body index).
                let (count, data) = match samples {
                    Samples::Depth(v) | Samples::Ir(v) => (v.len(), v.as_mut_ptr().cast()),
                    Samples::BodyIndex(v) => (v.len(), v.as_mut_ptr().cast()),
                    Samples::Rgb(_) => unreachable!(),
                };
                let frame: Object<SampleTable> = unsafe { self.interface.get(latest)? };
                self.captured_at = None;
                unsafe { (frame.table().copy)(frame.raw(), count as u32, data) }.ok()
            }
        }
    }
}
