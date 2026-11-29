//! File input discovery is demand-driven by authoring queries.

use std::{
    collections::HashMap,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use golden_assets::{
    AssetBinding, AssetId, AssetLocator, AssetPreparer, AssetRecord, AssetRequestId, AssetScope,
    PreparationAdmissionError,
};
use golden_video::shader::{FragmentFormat, FragmentUniform, inspect_uniforms};
use uuid::Uuid;

use crate::media::{
    protocol::ChannelReference,
    shader::source::{ReadSource, limits},
};

const MAX_FILES: usize = 64;
const RECHECK: Duration = Duration::from_millis(750);
type Layout = (Uuid, Arc<[FragmentUniform]>);

#[derive(Default)]
pub(crate) struct Catalog(Mutex<Option<Files>>);

struct Files {
    root: PathBuf,
    scope: AssetScope,
    preparer: AssetPreparer<ReadSource>,
    entries: HashMap<ChannelReference, Entry>,
}

struct Entry {
    binding: AssetBinding,
    format: FragmentFormat,
    request: Option<AssetRequestId>,
    accessed: Instant,
    next_read: Instant,
    code: Option<Arc<str>>,
    layout: Result<Option<Layout>, String>,
}

impl Catalog {
    pub(in crate::media) fn get(
        &self,
        root: &Path,
        reference: ChannelReference,
        format: FragmentFormat,
        file: &AssetLocator,
    ) -> Result<Option<Layout>, String> {
        let mut current = self.0.lock().expect("shader files lock");
        if current.is_none() {
            *current = Some(Files {
                root: root.to_path_buf(),
                scope: AssetScope::new(root).map_err(|error| error.to_string())?,
                preparer: AssetPreparer::new(ReadSource, limits()).map_err(|error| error.to_string())?,
                entries: HashMap::new(),
            });
        }
        let files = current.as_mut().unwrap();
        if files.root != root {
            files.scope.relocate(root).map_err(|error| error.to_string())?;
            files.root = root.to_path_buf();
            files.entries.clear();
        }
        files.get(reference, format, file)
    }

    pub(crate) fn revision(&self, reference: ChannelReference) -> Option<Uuid> {
        let current = self.0.lock().expect("shader files lock");
        Some(
            current
                .as_ref()?
                .entries
                .get(&reference)?
                .layout
                .as_ref()
                .ok()?
                .as_ref()?
                .0,
        )
    }
}

impl Files {
    fn get(
        &mut self,
        reference: ChannelReference,
        format: FragmentFormat,
        file: &AssetLocator,
    ) -> Result<Option<Layout>, String> {
        let now = Instant::now();
        let mut outcomes = Vec::new();
        self.preparer.drain(&mut outcomes, NonZeroUsize::new(8).unwrap());
        for outcome in outcomes {
            let Some(entry) = self
                .entries
                .values_mut()
                .find(|entry| entry.binding.record().id == outcome.asset && entry.request == Some(outcome.request))
            else {
                continue;
            };
            entry.request = None;
            match outcome.result {
                Ok(prepared) if prepared.is_current() => {
                    let code = prepared.value();
                    if entry.code.as_ref() != Some(code) {
                        let format = crate::media::shader::declared_file_format(entry.format, code);
                        entry.layout = inspect_uniforms(format, code)
                            .map(|uniforms| Some((Uuid::new_v4(), uniforms.into())))
                            .map_err(|error| error.to_string());
                        entry.code = Some(code.clone());
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    entry.code = None;
                    entry.layout = Err(error.to_string());
                }
            }
        }
        if self
            .entries
            .get(&reference)
            .is_some_and(|entry| entry.format != format || entry.binding.record().locator != *file)
        {
            self.entries.remove(&reference);
        }
        if !self.entries.contains_key(&reference) && self.entries.len() == MAX_FILES {
            let oldest = *self.entries.iter().min_by_key(|(_, entry)| entry.accessed).unwrap().0;
            self.entries.remove(&oldest);
        }
        let entry = self.entries.entry(reference).or_insert_with(|| Entry {
            binding: AssetBinding::new(AssetRecord {
                id: AssetId::new(),
                locator: file.clone(),
            }),
            format,
            request: None,
            accessed: now,
            next_read: now,
            code: None,
            layout: Ok(None),
        });
        entry.accessed = now;
        if entry.request.is_none() && now >= entry.next_read {
            match self.preparer.submit(self.scope.capture(&entry.binding)) {
                Ok(request) => {
                    entry.request = Some(request);
                    entry.next_read = now + RECHECK;
                }
                Err(PreparationAdmissionError::Full) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        entry.layout.clone()
    }
}

#[cfg(test)]
mod tests;
