use golden_video::web::{TEXTURE_INPUT_HEIGHT, TEXTURE_INPUT_WIDTH};

use super::*;

pub(super) const SLOTS: usize = crate::media::WEB_TEXTURE_SLOTS;

pub(super) fn extent() -> Extent2D {
    Extent2D::new(TEXTURE_INPUT_WIDTH, TEXTURE_INPUT_HEIGHT).unwrap()
}

#[derive(Default)]
pub(in crate::preview) struct Requests {
    project: Option<(u64, Arc<crate::media::WebProject>)>,
}

impl Requests {
    pub(in crate::preview) fn routes(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        notifier: &WorkerNotifier,
    ) -> Vec<Route> {
        if self.project.as_ref().map(|(previous, _)| *previous) != Some(generation) {
            self.project = runtime
                .capture_app(crate::media::texture_project)
                .ok()
                .and_then(Result::ok)
                .map(|project| (generation, project));
        }
        let Some((_, project)) = &self.project else {
            return Vec::new();
        };
        project
            .texture_sources(notifier)
            .into_iter()
            .map(|reference| Route {
                sink: Sink::Texture(project.clone()),
                source: PreviewSource::Channel { reference },
                thumbnail: None,
            })
            .collect()
    }
}
