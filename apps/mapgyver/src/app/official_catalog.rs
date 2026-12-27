//! Product-owned trust roots and distribution endpoint. The desktop manager
//! handles refresh, caching, dependency resolution and local consent.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::app::extension_releases::OfficialCatalog;
use std::io;

const ENDPOINT: &str = "https://golden-geek.github.io/GoldenExtensionLibrary/catalog/v1.json";
const KEYS: &str = include_str!("../../../../catalog/ed25519.pub");
const SEED: &[u8] = include_bytes!("../../../../catalog/library-seed.json");

/// Load the signed list shipped with this host without network access.
pub fn open() -> io::Result<OfficialCatalog> {
    let keys = KEYS
        .split_whitespace()
        .map(|value| {
            STANDARD
                .decode(value)
                .map_err(io::Error::other)?
                .try_into()
                .map_err(|_| io::Error::other("Invalid MapGyver catalog key length"))
        })
        .collect::<io::Result<Vec<[u8; 32]>>>()?;
    let endpoint = ENDPOINT.parse().map_err(io::Error::other)?;
    OfficialCatalog::new(endpoint, keys, SEED)
        .map(|catalog| catalog.with_cache_namespace("library".parse().expect("valid catalog cache namespace")))
        .map_err(|error| io::Error::other(error.message))
}
