//! Media Foundation capture runs on the camera worker. Callbacks hand off one owned frame.
mod controls;

use super::{WebcamControl, WebcamControlInfo, WebcamControlValue, WebcamDevice, WebcamMode};
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor};
use std::{
    collections::BTreeMap,
    ptr::null_mut,
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
};
use windows::Win32::{
    Media::{KernelStreaming::IKsControl, MediaFoundation::*},
    System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
};
use windows_core::{GUID, HRESULT, Interface, PCWSTR, PWSTR, Ref, implement};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub(super) struct Platform;

impl Platform {
    pub fn start() -> Result<Self, String> {
        // This dedicated thread owns the apartment and outlives its camera sources.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(os_error)?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(os_error(error));
            }
        }
        Ok(Self)
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn os_error(error: windows::core::Error) -> String {
    error.to_string()
}

fn attributes(count: u32) -> windows::core::Result<IMFAttributes> {
    let mut attributes = None;
    unsafe { MFCreateAttributes(&mut attributes, count)? };
    Ok(attributes.expect("MFCreateAttributes succeeded"))
}

fn device_attributes() -> windows::core::Result<IMFAttributes> {
    let attributes = attributes(2)?;
    unsafe {
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?
    };
    Ok(attributes)
}

fn read_string(attributes: &IMFAttributes, key: &GUID) -> windows::core::Result<String> {
    let (mut value, mut length) = (PWSTR::null(), 0);
    unsafe {
        attributes.GetAllocatedString(key, &mut value, &mut length)?;
        let text = if value.0.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(value.0, length as usize))
        };
        CoTaskMemFree(Some(value.0.cast()));
        Ok(text)
    }
}

pub(super) fn devices() -> Result<Vec<WebcamDevice>, String> {
    let attrs = device_attributes().map_err(os_error)?;
    let (mut items, mut count) = (null_mut(), 0);
    unsafe { MFEnumDeviceSources(&attrs, &mut items, &mut count) }.map_err(os_error)?;
    let mut devices = Vec::new();
    if !items.is_null() {
        // MF transfers each activation reference and the CoTaskMem array to the caller.
        unsafe {
            for activation in std::slice::from_raw_parts_mut(items, count as usize) {
                let Some(activation) = activation.take() else { continue };
                if let (Ok(id), Ok(name)) = (
                    read_string(&activation, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK),
                    read_string(&activation, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME),
                ) && !id.is_empty()
                {
                    devices.push(WebcamDevice { id, name });
                }
            }
            CoTaskMemFree(Some(items.cast()));
        }
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    devices.dedup_by(|a, b| a.id == b.id);
    Ok(devices)
}

struct Source(IMFMediaSource);

impl Drop for Source {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Shutdown() };
    }
}

type CameraControls = BTreeMap<WebcamControl, WebcamControlValue>;

pub(super) struct Device {
    reader: IMFSourceReader,
    controls: Option<IKsControl>,
    _source: Source,
    frames: Receiver<Result<Option<Vec<u8>>, String>>,
    layout: Arc<OnceLock<Layout>>,
    native_modes: Vec<(WebcamMode, IMFMediaType)>,
    original_controls: CameraControls,
}

impl Device {
    pub fn open(id: &str) -> Result<Self, String> {
        let attrs = device_attributes().map_err(os_error)?;
        let id: Vec<_> = id.encode_utf16().chain([0]).collect();
        unsafe {
            attrs.SetString(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                PCWSTR(id.as_ptr()),
            )
        }
        .map_err(os_error)?;
        let source = Source(unsafe { MFCreateDeviceSource(&attrs) }.map_err(os_error)?);
        let (send, frames) = mpsc::sync_channel(1);
        let layout = Arc::new(OnceLock::new());
        let callback: IMFSourceReaderCallback = Callback {
            send,
            layout: layout.clone(),
        }
        .into();
        let configuration = attributes(3).map_err(os_error)?;
        let reader = unsafe {
            configuration
                .SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)
                .map_err(os_error)?;
            configuration
                .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                .map_err(os_error)?;
            configuration
                .SetUINT32(&MF_SOURCE_READER_DISCONNECT_MEDIASOURCE_ON_SHUTDOWN, 1)
                .map_err(os_error)?;
            MFCreateSourceReaderFromMediaSource(&source.0, &configuration).map_err(os_error)?
        };
        unsafe {
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(os_error)?;
            reader.SetStreamSelection(VIDEO, true).map_err(os_error)?;
        }
        let mut native_modes = Vec::new();
        for index in 0..4096 {
            let media_type = match unsafe { reader.GetNativeMediaType(VIDEO, index) } {
                Ok(media_type) => media_type,
                Err(error) if error.code() == MF_E_NO_MORE_TYPES => break,
                Err(error) => return Err(os_error(error)),
            };
            if let Some(mode) = read_mode(&media_type).filter(WebcamMode::is_valid) {
                native_modes.push((mode, media_type));
            }
        }
        Ok(Self {
            reader,
            controls: source.0.cast().ok(),
            _source: source,
            frames,
            layout,
            native_modes,
            original_controls: BTreeMap::new(),
        })
    }

    pub fn modes(&self) -> Vec<WebcamMode> {
        let mut modes: Vec<_> = self.native_modes.iter().map(|(mode, _)| mode.clone()).collect();
        modes.sort_by(|a, b| {
            (a.width, a.height)
                .cmp(&(b.width, b.height))
                .then_with(|| {
                    (u64::from(a.fps_numerator) * u64::from(b.fps_denominator))
                        .cmp(&(u64::from(b.fps_numerator) * u64::from(a.fps_denominator)))
                })
                .then(a.format.cmp(&b.format))
        });
        modes.dedup();
        modes
    }

    pub fn controls(&self) -> Vec<WebcamControlInfo> {
        self.controls.as_ref().map(controls::inspect).unwrap_or_default()
    }

    pub fn apply_controls(&mut self, desired: &CameraControls) -> Option<String> {
        let available = self.controls();
        let mut rejected = Vec::new();
        for (&control, &value) in desired {
            let Some(info) = available.iter().find(|info| info.control == control) else {
                rejected.push(format!("{control:?}"));
                continue;
            };
            let valid = match value {
                WebcamControlValue::Auto => info.supports_auto,
                WebcamControlValue::Manual { value } => {
                    info.supports_manual
                        && (info.minimum..=info.maximum).contains(&value)
                        && (i64::from(value) - i64::from(info.minimum)) % i64::from(info.step) == 0
                }
            };
            if !valid
                || self
                    .controls
                    .as_ref()
                    .is_none_or(|ks| controls::set(ks, info, value).is_err())
            {
                rejected.push(info.label.clone());
            } else {
                self.original_controls.entry(control).or_insert(info.current);
            }
        }
        for info in &available {
            if !desired.contains_key(&info.control)
                && let Some(&original) = self.original_controls.get(&info.control)
                && let Some(ks) = &self.controls
            {
                if controls::set(ks, info, original).is_ok() {
                    self.original_controls.remove(&info.control);
                } else {
                    rejected.push(info.label.clone());
                }
            }
        }
        (!rejected.is_empty()).then(|| format!("The camera rejected these settings: {}.", rejected.join(", ")))
    }

    pub fn start(&self, requested: Option<&WebcamMode>) -> Result<(WebcamMode, TextureDescriptor), String> {
        let native_reader: IMFSourceReaderEx = self.reader.cast().map_err(os_error)?;
        let default_type = unsafe { self.reader.GetCurrentMediaType(VIDEO) }.ok();
        let default_mode = default_type.as_ref().and_then(read_mode);
        let candidates = self
            .native_modes
            .iter()
            .filter(|(mode, _)| requested.is_none_or(|wanted| wanted == mode));
        let mut candidates: Vec<_> = candidates.collect();
        if requested.is_none() {
            candidates.sort_by_key(|(mode, _)| default_mode.as_ref() != Some(mode));
        }
        if candidates.is_empty() {
            return Err("The selected Webcam capture mode is unavailable.".into());
        }
        let mut error = String::new();
        for (mode, native) in candidates {
            let configured = unsafe {
                (|| {
                    native_reader.SetNativeMediaType(VIDEO, native)?;
                    let output = MFCreateMediaType()?;
                    output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                    self.reader.SetCurrentMediaType(VIDEO, None, &output)?;
                    self.reader.GetCurrentMediaType(VIDEO)
                })()
            };
            let output = match configured {
                Ok(output) => output,
                Err(failure) => {
                    error = os_error(failure);
                    continue;
                }
            };
            let (width, height) = pair(unsafe { output.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(os_error)?);
            if (width, height) != (mode.width, mode.height) {
                error = "The converted frame dimensions differ from the capture mode.".into();
                continue;
            }
            let extent = Extent2D::new(width, height).map_err(|error| error.to_string())?;
            let stride =
                unsafe { output.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(-(width as i32 * 4), |stride| stride as i32);
            let _ = self.layout.set(Layout {
                width: width as usize,
                height: height as usize,
                stride,
            });
            self.request_frame()?;
            return Ok((
                mode.clone(),
                TextureDescriptor {
                    extent,
                    format: PixelFormat::Rgba8Unorm,
                    color_encoding: ColorEncoding::Srgb,
                    alpha_mode: AlphaMode::Opaque,
                },
            ));
        }
        Err(format!("Cannot start Webcam capture in the selected mode. {error}"))
    }

    fn request_frame(&self) -> Result<(), String> {
        // Async Source Reader requires all output pointers to be null.
        unsafe { self.reader.ReadSample(VIDEO, 0, None, None, None, None) }.map_err(os_error)
    }

    pub fn poll(&self) -> Result<Option<Vec<u8>>, String> {
        match self.frames.try_recv() {
            Ok(frame) => {
                let frame = frame?;
                self.request_frame()?;
                Ok(frame)
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("Webcam capture stopped.".into()),
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        if !self.original_controls.is_empty() {
            self.apply_controls(&BTreeMap::new());
        }
    }
}

fn pair(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

fn read_mode(media_type: &IMFMediaType) -> Option<WebcamMode> {
    let (width, height) = pair(unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) }.ok()?);
    let (fps_numerator, fps_denominator) = pair(unsafe { media_type.GetUINT64(&MF_MT_FRAME_RATE) }.ok()?);
    let subtype = unsafe { media_type.GetGUID(&MF_MT_SUBTYPE) }.ok()?;
    let fourcc = subtype.data1.to_le_bytes();
    let format = if subtype == MFVideoFormat_RGB32 {
        "RGB32".into()
    } else if subtype == MFVideoFormat_RGB24 {
        "RGB24".into()
    } else if fourcc.iter().all(|byte| byte.is_ascii_graphic())
        && (GUID {
            data1: subtype.data1,
            ..MFVideoFormat_NV12
        }) == subtype
    {
        String::from_utf8_lossy(&fourcc).into_owned()
    } else {
        format!("{subtype:?}")
    };
    Some(WebcamMode {
        width,
        height,
        fps_numerator,
        fps_denominator,
        format,
    })
}

#[derive(Clone, Copy)]
struct Layout {
    width: usize,
    height: usize,
    stride: i32,
}

#[implement(IMFSourceReaderCallback)]
struct Callback {
    send: SyncSender<Result<Option<Vec<u8>>, String>>,
    layout: Arc<OnceLock<Layout>>,
}

impl IMFSourceReaderCallback_Impl for Callback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _: u32,
        flags: u32,
        _: i64,
        sample: Ref<'_, IMFSample>,
    ) -> windows::core::Result<()> {
        let result = status.ok().map_err(os_error).and_then(|()| {
            let terminal = MF_SOURCE_READERF_ERROR
                | MF_SOURCE_READERF_ENDOFSTREAM
                | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED
                | MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED;
            if flags & terminal.0 as u32 != 0 {
                return Err("Webcam capture stopped or changed format.".into());
            }
            sample
                .as_ref()
                .map(|sample| {
                    self.layout
                        .get()
                        .ok_or_else(|| "Webcam frame layout is unavailable".to_owned())
                        .and_then(|layout| copy_sample(sample, *layout))
                })
                .transpose()
        });
        let _ = self.send.try_send(result);
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnEvent(&self, _: u32, _: Ref<'_, IMFMediaEvent>) -> windows::core::Result<()> {
        Ok(())
    }
}

fn copy_sample(sample: &IMFSample, layout: Layout) -> Result<Vec<u8>, String> {
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.map_err(os_error)?;
    if let Ok(buffer) = buffer.cast::<IMF2DBuffer2>() {
        let (mut first, mut pitch, mut start, mut length) = (null_mut(), 0, null_mut(), 0);
        unsafe {
            buffer.Lock2DSize(
                MF2DBuffer_LockFlags_Read,
                &mut first,
                &mut pitch,
                &mut start,
                &mut length,
            )
        }
        .map_err(os_error)?;
        // Lock2DSize owns the memory until Unlock2D and reports the entire accessible span.
        let result = if start.is_null() || first.is_null() {
            Err("Webcam buffer has no pixels".into())
        } else {
            let bytes = unsafe { std::slice::from_raw_parts(start, length as usize) };
            copy_pixels(
                bytes,
                first.addr().wrapping_sub(start.addr()),
                Layout {
                    stride: pitch,
                    ..layout
                },
            )
        };
        let _ = unsafe { buffer.Unlock2D() };
        return result;
    }
    let (mut start, mut length) = (null_mut(), 0);
    unsafe { buffer.Lock(&mut start, None, Some(&mut length)) }.map_err(os_error)?;
    let result = if start.is_null() {
        Err("Webcam buffer has no pixels".into())
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(start, length as usize) };
        let first = if layout.stride < 0 {
            (layout.height - 1) * layout.stride.unsigned_abs() as usize
        } else {
            0
        };
        copy_pixels(bytes, first, layout)
    };
    let _ = unsafe { buffer.Unlock() };
    result
}

fn copy_pixels(bytes: &[u8], first: usize, layout: Layout) -> Result<Vec<u8>, String> {
    let len = layout.width * 4;
    let pitch = layout.stride.unsigned_abs() as usize;
    let offset = pitch.checked_mul(layout.height - 1).ok_or("Invalid Webcam pitch")?;
    let other = if layout.stride < 0 {
        first.checked_sub(offset)
    } else {
        first.checked_add(offset)
    };
    if pitch < len || other.is_none_or(|other| other.max(first) > bytes.len().saturating_sub(len)) || bytes.len() < len
    {
        return Err("Webcam frame is shorter than its advertised layout".into());
    }
    let mut rgba = Vec::with_capacity(len * layout.height);
    for y in 0..layout.height {
        let offset = if layout.stride < 0 {
            first - y * pitch
        } else {
            first + y * pitch
        };
        for pixel in bytes[offset..offset + len].chunks_exact(4) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    Ok(rgba)
}
