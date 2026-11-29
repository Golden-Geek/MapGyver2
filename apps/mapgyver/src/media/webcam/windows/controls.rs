use super::{WebcamControl, WebcamControlInfo, WebcamControlValue};
use std::{ffi::c_void, mem::size_of};
use windows::{Win32::Media::KernelStreaming::*, core::GUID};

const AUTO: u32 = KSPROPERTY_CAMERACONTROL_FLAGS_AUTO as u32;
const MANUAL: u32 = KSPROPERTY_CAMERACONTROL_FLAGS_MANUAL as u32;

use WebcamControl::*;
const PROPERTIES: &[(WebcamControl, &str, GUID, u32)] = &[
    (
        Brightness,
        "Brightness",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_BRIGHTNESS.0 as u32,
    ),
    (
        Contrast,
        "Contrast",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_CONTRAST.0 as u32,
    ),
    (
        Hue,
        "Hue",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_HUE.0 as u32,
    ),
    (
        Saturation,
        "Saturation",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_SATURATION.0 as u32,
    ),
    (
        Sharpness,
        "Sharpness",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_SHARPNESS.0 as u32,
    ),
    (
        Gamma,
        "Gamma",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_GAMMA.0 as u32,
    ),
    (
        WhiteBalance,
        "White Balance",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_WHITEBALANCE.0 as u32,
    ),
    (
        BacklightCompensation,
        "Backlight Compensation",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_BACKLIGHT_COMPENSATION.0 as u32,
    ),
    (
        Gain,
        "Gain",
        PROPSETID_VIDCAP_VIDEOPROCAMP,
        KSPROPERTY_VIDEOPROCAMP_GAIN.0 as u32,
    ),
    (
        Exposure,
        "Exposure",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_EXPOSURE.0 as u32,
    ),
    (
        Focus,
        "Focus",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_FOCUS.0 as u32,
    ),
    (
        Zoom,
        "Zoom",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_ZOOM.0 as u32,
    ),
    (
        Pan,
        "Pan",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_PAN.0 as u32,
    ),
    (
        Tilt,
        "Tilt",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_TILT.0 as u32,
    ),
    (
        Roll,
        "Roll",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_ROLL.0 as u32,
    ),
    (
        Iris,
        "Iris",
        PROPSETID_VIDCAP_CAMERACONTROL,
        KSPROPERTY_CAMERACONTROL_IRIS.0 as u32,
    ),
];

fn property(set: GUID, id: u32, flags: u32) -> KSIDENTIFIER {
    KSIDENTIFIER {
        Anonymous: KSIDENTIFIER_0 {
            Anonymous: KSIDENTIFIER_0_0 {
                Set: set,
                Id: id,
                Flags: flags,
            },
        },
    }
}

pub(super) fn inspect(ks: &IKsControl) -> Vec<WebcamControlInfo> {
    PROPERTIES
        .iter()
        .filter_map(|&(control, label, set, id)| {
            let request = KSPROPERTY_CAMERACONTROL_S {
                Property: property(set, id, KSPROPERTY_TYPE_GET),
                ..Default::default()
            };
            let mut current = KSPROPERTY_CAMERACONTROL_S::default();
            let length = query(ks, &request, &mut current).ok()?;
            // Some camera drivers fill the structure and report zero bytes on success.
            if length != 0 && length < size_of_val(&current) {
                return None;
            }
            // Legacy camera and video-processing properties use the same value layout.
            let value = if current.Flags & AUTO != 0 {
                WebcamControlValue::Auto
            } else {
                WebcamControlValue::Manual { value: current.Value }
            };
            let (access, range) = support(ks, set, id)?;
            if access & KSPROPERTY_TYPE_SET == 0 {
                return None;
            }
            let supports_auto = (current.Capabilities | current.Flags) & AUTO != 0;
            let supports_manual =
                range.is_some() && ((current.Capabilities | current.Flags) & MANUAL != 0 || current.Capabilities == 0);
            if !supports_auto && !supports_manual {
                return None;
            }
            let (minimum, maximum, step) = range.unwrap_or((current.Value, current.Value, 1));
            Some(WebcamControlInfo {
                control,
                label: label.into(),
                minimum,
                maximum,
                step,
                current: value,
                value: current.Value,
                supports_auto,
                supports_manual,
            })
        })
        .collect()
}

pub(super) fn set(ks: &IKsControl, info: &WebcamControlInfo, value: WebcamControlValue) -> windows::core::Result<()> {
    let &(_, _, set, id) = PROPERTIES
        .iter()
        .find(|&&(control, ..)| control == info.control)
        .expect("known camera control");
    let (flags, value) = match value {
        WebcamControlValue::Auto => (AUTO, info.minimum),
        WebcamControlValue::Manual { value } => (MANUAL, value),
    };
    let request = KSPROPERTY_CAMERACONTROL_S {
        Property: property(set, id, KSPROPERTY_TYPE_SET),
        Value: value,
        Flags: flags,
        Capabilities: 0,
    };
    let mut data = request;
    query(ks, &request, &mut data).map(|_| ())
}

fn query<T, R>(ks: &IKsControl, request: &R, data: &mut T) -> windows::core::Result<usize> {
    let mut returned = 0;
    unsafe {
        ks.KsProperty(
            std::ptr::from_ref(request).cast::<KSIDENTIFIER>(),
            size_of::<R>() as u32,
            (data as *mut T).cast::<c_void>(),
            size_of::<T>() as u32,
            &mut returned,
        )?;
    }
    Ok(returned as usize)
}

fn support(ks: &IKsControl, set: GUID, id: u32) -> Option<(u32, Option<(i32, i32, u32)>)> {
    let request = property(set, id, KSPROPERTY_TYPE_BASICSUPPORT);
    #[repr(align(8))]
    struct SupportBuffer([u8; 1024]);
    let mut data = SupportBuffer([0; 1024]);
    let Ok(length) = query(ks, &request, &mut data) else {
        let mut access = 0u32;
        return (query(ks, &request, &mut access).ok()? == size_of::<u32>()).then_some((access, None));
    };
    let bytes = data.0.get(..length)?;
    let access = read_u32(bytes, 0)?;
    let range = ranges(bytes);
    Some((access, range))
}

fn ranges(bytes: &[u8]) -> Option<(i32, i32, u32)> {
    let mut offset = size_of::<KSPROPERTY_DESCRIPTION>();
    let count = read_u32(bytes, offset - 8)?;
    for _ in 0..count {
        let kind = read_u32(bytes, offset)?;
        let size = read_u32(bytes, offset + 4)? as usize;
        let members = read_u32(bytes, offset + 8)? as usize;
        let flags = read_u32(bytes, offset + 12)?;
        offset += size_of::<KSPROPERTY_MEMBERSHEADER>();
        let end = offset.checked_add(size.checked_mul(members)?)?;
        let list = bytes.get(offset..end)?;
        if members == 1 && flags & KSPROPERTY_MEMBER_FLAG_DEFAULT == 0 {
            let (minimum, maximum, step) = match kind {
                // Some camera drivers tag a stepping structure as a plain range.
                KSPROPERTY_MEMBER_STEPPEDRANGES | KSPROPERTY_MEMBER_RANGES
                    if size == size_of::<KSPROPERTY_STEPPING_LONG>() =>
                {
                    (
                        read_u32(list, 8)? as i32,
                        read_u32(list, 12)? as i32,
                        read_u32(list, 0)?.max(1),
                    )
                }
                KSPROPERTY_MEMBER_RANGES if size == size_of::<KSPROPERTY_BOUNDS_LONG>() => {
                    (read_u32(list, 0)? as i32, read_u32(list, 4)? as i32, 1)
                }
                _ => {
                    offset = end;
                    continue;
                }
            };
            return (minimum <= maximum).then_some((minimum, maximum, step));
        }
        offset = end;
    }
    None
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}
