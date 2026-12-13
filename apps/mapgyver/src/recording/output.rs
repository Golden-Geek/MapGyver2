use super::{FolderLayout, Spec, VideoCollision};
use chrono::{DateTime, Local};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::TempPath;

pub(super) const AUDIO_FILE: &str = "Audio.wav";
const MANIFEST_FILE: &str = "take.json";

pub(super) struct Staging {
    pub(super) path: PathBuf,
    pub(super) preserve: bool,
    folder: PathBuf,
    shared_suffix: Option<String>,
}

impl Staging {
    pub(super) fn create(root: &Path, spec: &Spec) -> Result<Self, String> {
        let started = DateTime::<Local>::from(spec.requested_at);
        let directory = root.join(&spec.directory);
        let folder = match spec.folder_layout {
            FolderLayout::PerRecording | FolderLayout::Direct => directory,
            FolderLayout::Hour => directory.join(started.format("%Y-%m-%d_%H").to_string()),
            FolderLayout::Day => directory.join(started.format("%Y-%m-%d").to_string()),
        };
        fs::create_dir_all(&folder).map_err(|error| format!("Could not create {}: {error}", folder.display()))?;
        let timestamp = started.format("%Y-%m-%d_%H-%M-%S%.3f").to_string();
        if matches!(spec.folder_layout, FolderLayout::PerRecording) {
            for number in 1.. {
                let name = numbered(&timestamp, number);
                let path = folder.join(format!("{name}.partial"));
                match fs::create_dir(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(format!("Could not create {}: {error}", path.display())),
                }
                let staging = Self {
                    path,
                    preserve: false,
                    folder: folder.join(name),
                    shared_suffix: None,
                };
                if !path_exists(&staging.folder)? {
                    return Ok(staging);
                }
            }
            unreachable!("recording folder numbering exhausted");
        }

        let shared_suffix = format!("{timestamp}-{}", spec.id);
        let path = folder.join(format!("Take-{shared_suffix}.partial"));
        fs::create_dir(&path).map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        Ok(Self {
            path,
            preserve: false,
            folder,
            shared_suffix: Some(shared_suffix),
        })
    }

    pub(super) fn publish_media(
        &self,
        videos: &[String],
        has_audio: bool,
        collision: VideoCollision,
    ) -> Result<OutputFiles, String> {
        let Some(suffix) = &self.shared_suffix else {
            return Ok(OutputFiles {
                videos: videos.to_vec(),
                audio: has_audio.then(|| AUDIO_FILE.into()),
            });
        };
        let videos = match collision {
            VideoCollision::AddSuffix => videos
                .iter()
                .map(|name| self.publish_unique(name, name))
                .collect::<Result<_, _>>()?,
            VideoCollision::Overwrite => {
                for name in videos {
                    validate_overwrite(&self.folder.join(name))?;
                }
                for name in videos {
                    let destination = self.folder.join(name);
                    fs::rename(self.path.join(name), &destination)
                        .map_err(|error| format!("Could not save {}: {error}", destination.display()))?;
                }
                videos.to_vec()
            }
        };
        let audio = has_audio
            .then(|| self.publish_unique(AUDIO_FILE, &format!("Audio-{suffix}.wav")))
            .transpose()?;
        Ok(OutputFiles { videos, audio })
    }

    pub(super) fn publish_manifest(&mut self, manifest: &[u8]) -> Result<PathBuf, String> {
        fs::write(self.path.join(MANIFEST_FILE), manifest).map_err(|error| error.to_string())?;
        if let Some(suffix) = &self.shared_suffix {
            self.publish_unique(MANIFEST_FILE, &format!("take-{suffix}.json"))?;
            self.preserve = false;
        } else {
            fs::rename(&self.path, &self.folder)
                .map_err(|error| format!("Could not finalize the take folder: {error}"))?;
        }
        Ok(self.folder.clone())
    }

    fn publish_unique(&self, staged: &str, preferred: &str) -> Result<String, String> {
        let (stem, extension) = preferred.rsplit_once('.').expect("recording file has an extension");
        let mut source = TempPath::try_from_path(self.path.join(staged)).map_err(|error| error.to_string())?;
        source.disable_cleanup(true);
        for number in 1.. {
            let name = format!("{}.{extension}", numbered(stem, number));
            let destination = self.folder.join(&name);
            if path_exists(&destination)? {
                continue;
            }
            match source.persist_noclobber(&destination) {
                Ok(()) => return Ok(name),
                Err(error) if error.error.kind() == ErrorKind::AlreadyExists => source = error.path,
                Err(error) => return Err(format!("Could not save {}: {}", destination.display(), error.error)),
            }
        }
        unreachable!("recording file numbering exhausted");
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.preserve
            && let Ok(entries) = fs::read_dir(&self.path)
        {
            // Only remove files directly inside the staging directory owned by this take.
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
            let _ = fs::remove_dir(&self.path);
        }
    }
}

pub(super) struct OutputFiles {
    pub(super) videos: Vec<String>,
    pub(super) audio: Option<String>,
}

fn numbered(stem: &str, number: u64) -> String {
    if number == 1 {
        stem.into()
    } else {
        format!("{stem}-{number}")
    }
}

fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
}

fn validate_overwrite(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(format!("{} is not a regular video file", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
}
