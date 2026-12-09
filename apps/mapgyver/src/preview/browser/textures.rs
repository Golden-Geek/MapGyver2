use std::time::{Duration, Instant};

use golden_video::web::{TEXTURE_INPUT_HEIGHT, TEXTURE_INPUT_WIDTH};

use super::*;

pub(super) const SLOTS: usize = crate::media::WEB_TEXTURE_SLOTS;
const INTERVAL: Duration = Duration::from_millis(50);
const RETRY: Duration = Duration::from_secs(1);

pub(super) fn extent() -> Extent2D {
    Extent2D::new(TEXTURE_INPUT_WIDTH, TEXTURE_INPUT_HEIGHT).unwrap()
}

#[derive(Default)]
pub(super) struct Service {
    project: Option<(u64, Arc<crate::media::WebProject>)>,
    owner: Option<Owner>,
    last_error: Option<String>,
    next: Option<Instant>,
}

impl Service {
    pub(super) fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        now: Instant,
        notifier: &WorkerNotifier,
        open: impl FnOnce() -> Result<Owner, String>,
    ) -> Instant {
        if self.project.as_ref().map(|(previous, _)| *previous) != Some(generation) {
            self.owner = None;
            self.next = None;
            self.project = runtime
                .capture_app(crate::media::texture_project)
                .ok()
                .and_then(Result::ok)
                .map(|project| (generation, project));
        }
        let Some((_, project)) = &self.project else {
            return now + RETRY;
        };
        let sources = project.texture_sources(notifier);
        if sources.is_empty() {
            self.owner = None;
            self.next = None;
            return now + Duration::from_secs(10);
        }
        if let Some(next) = self.next.filter(|next| *next > now) {
            return next;
        }
        let routes = sources
            .into_iter()
            .map(|reference| Route {
                sink: Sink::Texture(project.clone()),
                source: PreviewSource::Channel { reference },
                thumbnail: false,
                thumbnail_position: None,
            })
            .collect();
        let result = (|| {
            if self.owner.is_none() {
                self.owner = Some(open()?);
            }
            let owner = self.owner.as_mut().unwrap();
            owner.service(
                runtime,
                generation,
                routes,
                #[cfg(not(all(windows, feature = "native-video")))]
                None,
                #[cfg(not(all(windows, feature = "native-video")))]
                false,
            )?;
            if owner.renderer.snapshot().state == RuntimeState::Stopped {
                return Err("Texture renderer stopped".into());
            }
            Ok(())
        })();
        let error = result.err();
        if error != self.last_error
            && let Some(error) = &error
        {
            eprintln!("[mapgyver-web-textures] {error}");
        }
        let next = now
            + if error.is_some() {
                self.owner = None;
                RETRY
            } else {
                INTERVAL
            };
        self.last_error = error;
        self.next = Some(next);
        next
    }
}
