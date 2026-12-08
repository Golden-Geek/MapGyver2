pub(crate) fn valid_address(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 1023 && !value.contains('\0')
}

// OMT truncates its discovery label to 63 characters including the hostname.
// Leave room for a Windows computer name and " ()".
const MAX_NAME_BYTES: usize = 45;

pub(crate) fn valid_sender(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.len() <= MAX_NAME_BYTES
        && !name.chars().any(|c| c.is_control() || matches!(c, '(' | ')'))
}

pub(crate) fn automatic_sender(label: &str) -> String {
    let mut name = "MapGyver - ".to_owned();
    for c in label.trim().chars() {
        let c = if c.is_control() || matches!(c, '(' | ')') {
            '_'
        } else {
            c
        };
        if name.len() + c.len_utf8() > MAX_NAME_BYTES {
            break;
        }
        name.push(c);
    }
    name.trim_end().into()
}

// VMX encodes images no smaller than 16 x 16. The output extent is bounded separately.
pub(crate) fn valid_extent(extent: golden_video::Extent2D) -> bool {
    extent.width() >= 16 && extent.height() >= 16
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod sdk;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use sdk::{Receiver, discovery};
#[cfg(all(windows, target_arch = "x86_64", feature = "native-video"))]
pub(crate) use sdk::{Sender, active_sender_names};
