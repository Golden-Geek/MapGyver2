//! App Control endpoint configuration and server selection.

mod builtins;
mod delivery;
mod discovery;
mod inspector;
pub(crate) mod playback;

pub use builtins::{BuiltIns, StateFields};
pub(crate) use discovery::{Directory, start};
pub(crate) use inspector::{NAMESPACE, inspect};

use golden_core::{parameter::ParameterEnumOption, transport::oscquery::Service};
use std::{
    net::{Ipv4Addr, SocketAddr},
    num::NonZeroU16,
    path::Path,
};

/// An App Control's OSCQuery endpoint selection.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Connection {
    /// Match the selected executable to an advertised app.
    Auto(String),
    /// Resolve a saved DNS-SD service identity.
    Service(String),
    /// Query a port on the local machine.
    LocalPort(NonZeroU16),
}

/// A discovered service and the application name obtained from it.
pub struct Advertisement<'a> {
    /// DNS-SD identity and the service's current addresses.
    pub service: &'a Service,
    /// The name from HOST_INFO, when available.
    pub name: Option<&'a str>,
}

/// Why a configured connection cannot yet be resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unresolved {
    /// The selected service or executable match is absent.
    Waiting,
    /// More than one service matches the executable at the same priority.
    Ambiguous,
}

impl Connection {
    pub(super) fn from_parameters(executable: &str, mode: &str, service: &str, port: i32) -> Result<Self, String> {
        match mode {
            "Auto" => {
                // Projects can carry paths authored on either kind of host.
                let file_name = executable.rsplit(['/', '\\']).next().unwrap_or(executable);
                let name = Path::new(file_name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|name| !name.is_empty())
                    .ok_or("OSCQuery Auto needs an app name")?;
                Ok(Self::Auto(name.to_owned()))
            }
            "Service" if !service.is_empty() => Ok(Self::Service(service.to_owned())),
            "Service" => Err("Select an OSCQuery server".into()),
            "LocalPort" => u16::try_from(port)
                .ok()
                .and_then(NonZeroU16::new)
                .map(Self::LocalPort)
                .ok_or_else(|| "Enter an OSCQuery port between 1 and 65535".into()),
            _ => Err("Unknown OSCQuery connection mode".into()),
        }
    }

    /// Resolve the HTTP addresses for this connection from the current discovery snapshot.
    pub fn addresses(&self, advertised: &[Advertisement<'_>]) -> Result<Vec<SocketAddr>, Unresolved> {
        match self {
            Self::LocalPort(port) => Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port.get()))]),
            Self::Service(id) => advertised
                .iter()
                .find(|entry| entry.service.id.eq_ignore_ascii_case(id))
                .map(|entry| entry.service.addresses.clone())
                .ok_or(Unresolved::Waiting),
            Self::Auto(name) => {
                let name = name.to_lowercase();
                let matches = || {
                    advertised.iter().filter(|entry| {
                        let server_name = entry.name.unwrap_or(&entry.service.label);
                        server_name.to_lowercase() == name
                    })
                };
                let local = unique(matches().filter(|entry| entry.service.local))?;
                let selected = match local {
                    Some(entry) => Some(entry),
                    None => unique(matches())?,
                };
                selected
                    .map(|entry| entry.service.addresses.clone())
                    .ok_or(Unresolved::Waiting)
            }
        }
    }
}

fn unique<'a>(
    mut matches: impl Iterator<Item = &'a Advertisement<'a>>,
) -> Result<Option<&'a Advertisement<'a>>, Unresolved> {
    let first = matches.next();
    if matches.next().is_some() {
        Err(Unresolved::Ambiguous)
    } else {
        Ok(first)
    }
}

pub(super) fn connection_options() -> Vec<ParameterEnumOption> {
    let mut options = crate::parameters::enum_options(&["Auto", "Service", "LocalPort"]);
    options[1].label = "Select Server".into();
    options[2].label = "Local Port".into();
    options
}
