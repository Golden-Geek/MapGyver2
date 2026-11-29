#[cfg(linux_web)]
#[path = "transport_linux.rs"]
mod platform;
#[cfg(macos_web)]
#[path = "transport_macos.rs"]
mod platform;
#[cfg(native_d3d11)]
#[path = "transport_windows.rs"]
mod platform;

pub(crate) use platform::*;

#[cfg(portable_web)]
#[path = "transport_portable.rs"]
mod portable;
#[cfg(portable_web)]
pub(crate) use portable::Frames;
