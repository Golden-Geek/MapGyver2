use golden_core::app::{DesktopHostConfig, FrontendDevServerConfig, ProjectFileSpec, ProjectLifecycle, UiServerConfig};

pub(crate) mod labels;
pub mod official_catalog;
pub(crate) mod render_quality;
mod updates;

golden_core::define_node_enum!(
    pub enum AppNode {
        MediaManager(crate::media::MediaManagerNode),
        MediaFolder(crate::media::MediaFolderNode),
        Media(crate::media::MediaNode),
        ParticleScene(crate::media::particle::SceneNode),
        Particles(crate::media::particle::ParticlesNode),
        ParticleFolder(crate::media::particle::FolderNode),
        ParticleEmitter(crate::media::particle::EmitterNode),
        ParticleLight(crate::media::particle::LightNode),
        ParticleDirectionalForce(crate::media::particle::DirectionalForceNode),
        ParticleVortex(crate::media::particle::VortexNode),
        ParticleOpticalForce(crate::media::particle::optical::ForceNode),
        ParticleOpticalEmitter(crate::media::particle::optical::EmitterNode),
        ParticleFieldForce(crate::media::particle::forces::FieldNode),
        ParticleEmitterGroup(crate::media::particle::groups::EmitterGroupNode),
        ParticleLightGroup(crate::media::particle::groups::LightGroupNode),
        ParticleForceGroup(crate::media::particle::groups::ForceGroupNode),
        ParticleGroupPattern(crate::media::particle::groups::PatternNode),
        ParticleGroupPatternLayer(crate::media::particle::groups::PatternLayerNode),
        ParticleCamera(crate::media::particle::CameraNode),
        ParticleBehaviorDefinition(crate::media::particle::behavior::DefinitionNode),
        ParticleBehaviorInstance(crate::media::particle::behavior::InstanceNode),
        Sequence(golden_timeline::nodes::SequenceNode => crate::media::sequence::timeline),
        SequenceCueManager(golden_timeline::nodes::CueManagerNode),
        SequenceGroup(golden_timeline::nodes::GroupNode),
        SequenceCue(golden_timeline::nodes::CueNode),
        SequenceAudioLayer(golden_timeline::nodes::AudioLayerNode),
        SequenceVideoLayer(golden_timeline::nodes::VideoLayerNode),
        SequenceCurveLayer(golden_timeline::nodes::CurveLayerNode),
        SequenceTriggerLayer(golden_timeline::nodes::TriggerLayerNode),
        SequenceTrigger(golden_timeline::nodes::TimedTriggerNode),
        SequenceBlock(golden_timeline::nodes::BlockNode),
        SequenceClipLayer(golden_timeline::nodes::ClipLayerNode),
        SequenceClip(golden_timeline::nodes::ClipNode),
        SequenceMediaLayer(crate::media::sequence::MediaLayerNode),
        SequenceMediaBlock(crate::media::sequence::MediaBlockNode),
        SequenceGoldenPresetLayer(crate::media::sequence::preset_track::PresetLayerNode),
        SequenceGoldenPresetBlock(crate::media::sequence::preset_track::PresetBlockNode),
        SequenceFileAudioLayer(crate::media::sequence::audio_clip::AudioLayerNode),
        SequenceAudioBlock(crate::media::sequence::audio_clip::AudioBlockNode),
        SequenceAnimationLane(crate::media::sequence::animation::AnimationLane),
        SequenceAnimationKey(crate::media::sequence::animation::StepKey),
        SequencePositioning(crate::media::sequence::PositioningNode),
        MediaFx(crate::media::FxManagerNode),
        FxBrightness(crate::media::fx::builtin::Brightness),
        FxCurves(crate::media::fx::builtin::Curves),
        FxHsl(crate::media::fx::builtin::Hsl),
        FxLevels(crate::media::fx::builtin::Levels),
        FxBloom(crate::media::fx::builtin::Bloom),
        FxBlur(crate::media::fx::builtin::Blur),
        FxChromatic(crate::media::fx::builtin::Chromatic),
        FxEdge(crate::media::fx::builtin::Edge),
        FxChromaKey(crate::media::fx::builtin::ChromaKey),
        FxThreshold(crate::media::fx::builtin::Threshold),
        FxDelay(crate::media::fx::builtin::Delay),
        FxFeedbackLoop(crate::media::fx::builtin::FeedbackLoop),
        FxOpticalFlow(crate::media::fx::builtin::OpticalFlow),
        FxKaleidoscope(crate::media::fx::builtin::Kaleidoscope),
        FxMirror(crate::media::fx::builtin::Mirror),
        FxLut(crate::media::fx::builtin::Lut),
        FxNoiseReduction(crate::media::fx::builtin::NoiseReduction),
        FxFilmGrain(crate::media::fx::builtin::FilmGrain),
        FxLensFlare(crate::media::fx::builtin::LensFlare),
        FxExtract(crate::media::fx::builtin::Extract),
        FxColorKey(crate::media::fx::builtin::ColorKey),
        FxPixelate(crate::media::fx::builtin::Pixelate),
        FxVignette(crate::media::fx::builtin::Vignette),
        FxDisplacement(crate::media::fx::builtin::Displacement),
        FxPixelSorting(crate::media::fx::builtin::PixelSorting),
        FxStrobe(crate::media::fx::builtin::Strobe),
        ReferenceMedia(crate::media::ReferenceNode),
        ReferenceOutput(crate::media::ReferenceOutputNode),
        MediaChannels(crate::media::channels::ChannelsNode),
        MediaChannel(crate::media::ChannelNode),
        TextEffects(crate::media::text::EffectsNode),
        TextColorEffect(crate::media::text::ColorEffect),
        TextGradientEffect(crate::media::text::GradientEffect),
        TextCharacterOffsetEffect(crate::media::text::CharacterOffsetEffect),
        TextOpacityEffect(crate::media::text::OpacityEffect),
        TextPositionEffect(crate::media::text::PositionEffect),
        TextRotationEffect(crate::media::text::RotationEffect),
        NdiAudioRoute(crate::audio::NdiAudioRouteNode),
        MediaCommand(crate::media::MediaCommandNode),
        MediaAsset(crate::media::AssetNode),
        Application(crate::applications::AppControlNode),
        ApplicationArgument(crate::applications::ArgumentNode),
        ApplicationEnvironment(crate::applications::EnvironmentNode),
        OscQueryAction(crate::matrix::oscquery_actions::ActionNode),
        CompositionPlacement(crate::media::composition::PlacementNode),
        MatrixElement(crate::matrix::ElementNode),
        MatrixColumn(crate::matrix::ColumnNode),
        MatrixColumnGroup(crate::matrix::ColumnGroupNode),
        MatrixCell(crate::matrix::CellNode),
        ScreenManager(crate::screens::ScreenManagerNode),
        Screen(crate::screens::ScreenNode),
        Surface(crate::screens::SurfaceNode),
        Mask(crate::screens::MaskNode),
        MaskPoint(crate::screens::MaskPointNode),
        WarpGrid(crate::screens::WarpGridNode),
        WarpPoint(crate::screens::WarpPointNode),
        VideoPreferences(crate::preferences::VideoPreferencesNode),
        RenderQuality(render_quality::RenderQualityNode),
        AudioPreferences(crate::audio::AudioPreferencesNode),
        AudioOutput(crate::audio::OutputNode),
        Recorder(crate::recording::RecorderNode),
        RecorderTrack(crate::recording::TrackNode),
    }
);

pub type AppEngine = golden_core::engine::Engine<AppNode>;
pub(crate) const DISPLAY_NAME: &str = "MapGyver 2";

include!(concat!(env!("OUT_DIR"), "/ui_assets.rs"));

impl ProjectLifecycle for AppNode {
    #[cfg(particle_gpu)]
    fn register_extension_modules(
        modules: &mut golden_core::extensions::ModuleExtensions<'_>,
    ) -> golden_core::extensions::ContractResult<()> {
        #[cfg(native_d3d11)]
        crate::media::extensions::scene::register(modules)?;
        golden_core::extensions::register_video_extensions(modules, 128 * 1024 * 1024)
    }

    fn register_extensions(
        builder: &mut golden_core::extensions::ExtensionBuilder<'_>,
    ) -> golden_core::extensions::ContractResult<()> {
        crate::media::prepared_color::register(builder)?;
        crate::media::extensions::register(builder)
    }

    fn prepare_extension_catalog_with_context(
        entry: &golden_core::extensions::ResolvedContribution,
        context: &golden_core::extensions::ExtensionCatalogContext<'_>,
    ) -> golden_core::extensions::ContractResult<golden_core::blueprints::BlueprintDecl<Self>> {
        crate::media::extensions::prepare_catalog(entry, context)
    }

    #[cfg(particle_gpu)]
    fn apply_extension_viewport_pointer(
        engine: &AppEngine,
        view: &golden_core::extensions::QualifiedId,
        target: golden_core::node::NodeId,
        tool: &golden_core::extensions::LocalId,
        client: &golden_core::application::UiClientLease,
        gesture: uuid::Uuid,
        input: golden_core::extensions::ExtensionViewportPointer,
    ) -> Result<(), String> {
        crate::media::extensions::apply_viewport_pointer(engine, view, target, tool, client, gesture, input)
    }

    fn validate_project_file(project: &golden_core::engine::ProjectFile) -> Result<(), String> {
        crate::media::validate_project_file(project)
    }

    fn project_lifecycle_limits() -> golden_core::engine::LifecycleLimits {
        // The admitted 100k-instance document now has real declared parameter children.
        // Bound generated expansion explicitly; keep Golden's shared runaway-pass limit.
        golden_core::engine::LifecycleLimits {
            max_work: std::num::NonZeroUsize::new(4_194_304).unwrap(),
            ..Default::default()
        }
    }

    fn application_id() -> &'static str {
        "mapgyver"
    }

    fn application_version() -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn application_display_name() -> &'static str {
        DISPLAY_NAME
    }

    fn project_file_spec() -> ProjectFileSpec {
        ProjectFileSpec::new("MapGyver 2 Project", "mapgyver")
    }

    fn app_data_directory_name() -> &'static str {
        "MapGyver"
    }

    fn oscquery_default_port() -> u16 {
        43000
    }

    fn preferences_tree(default_data_folder: String) -> golden_core::edit::NodeTree {
        crate::preferences::tree(default_data_folder)
    }

    fn project_settings_tree() -> Option<golden_core::edit::NodeTree> {
        Some(render_quality::tree())
    }

    fn presets_enabled() -> bool {
        true
    }

    fn initialize_new_project(engine: &mut AppEngine) -> Result<(), String> {
        crate::media::initialize(engine);
        crate::screens::initialize(engine);
        crate::recording::initialize(engine);
        Ok(())
    }

    fn configure_engine(engine: &mut AppEngine) -> Result<(), String> {
        if let Some(AppNode::Folder(folder)) = engine.nodes.get_mut(engine.root) {
            folder.allow_authored_items();
        }
        crate::media::creation::register(engine);
        engine.register_reference_filter(
            crate::matrix::oscquery_actions::TARGET_FILTER,
            crate::matrix::oscquery_actions::filter_target,
        );
        Ok(())
    }

    fn project_opened(engine: &mut AppEngine) -> Result<(), String> {
        // New candidates may still hold their initialization forest as queued edits.
        engine.apply_edits().map_err(|error| error.to_string())?;
        render_quality::restore_group_metadata(engine)?;
        crate::recording::ensure(engine)?;
        crate::screens::host_inventory::prepare(engine)?;
        crate::matrix::play_at_load(engine)
    }

    fn query_app_operation(
        engine: &AppEngine,
        namespace: &str,
        operation: &str,
        payload: &serde_json::Value,
    ) -> Option<Result<serde_json::Value, String>> {
        if namespace == crate::media::protocol::MEDIA_NAMESPACE {
            crate::media::query_operation(engine, operation, payload)
        } else if namespace == crate::screens::protocol::SCREEN_NAMESPACE {
            crate::screens::query_operation(engine, operation, payload)
        } else if namespace == crate::audio::NAMESPACE && operation == "inspect-output" {
            Some(crate::audio::inspect(engine))
        } else if namespace == crate::recording::NAMESPACE && operation == "inspect" {
            Some(crate::recording::inspect(engine))
        } else if namespace == crate::recording::NAMESPACE && operation == "inspect-export" {
            Some(crate::recording::inspect_export(engine, payload))
        } else {
            None
        }
    }

    fn apply_app_operation(
        engine: &mut AppEngine,
        namespace: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        if namespace == crate::media::protocol::MEDIA_NAMESPACE {
            crate::media::apply_operation(engine, operation, payload)
        } else if namespace == crate::matrix::controls::NAMESPACE {
            crate::matrix::controls::apply(engine, operation, payload)
        } else if namespace == crate::screens::protocol::SCREEN_NAMESPACE {
            crate::screens::apply_operation(engine, operation, payload)
        } else if namespace == crate::recording::NAMESPACE {
            crate::recording::apply(engine, operation, payload)
        } else {
            Err(format!("unsupported app operation '{namespace}.{operation}'"))
        }
    }

    fn prepare_project_candidate(engine: &mut AppEngine) -> Result<(), String> {
        #[cfg(particle_gpu)]
        crate::media::extensions::prepare_animation_tracks(engine)?;
        crate::media::sequence::outputs::prepare_project(engine)?;
        crate::media::validate_project(engine)?;
        crate::recording::validate(engine)?;
        crate::screens::validate_project(engine)
    }

    fn settle_pending_operations(engine: &mut AppEngine) -> Result<(), String> {
        #[cfg(feature = "video-files")]
        crate::media::sequence::settle_video_lengths(engine)?;
        crate::media::sequence::preset_track::update_project(engine);
        Ok(())
    }

    fn validate_ui_intent(engine: &AppEngine, intent: &golden_core::ui_sync::UiEditIntent) -> Result<(), String> {
        crate::media::structure::validate_ui_intent(engine, intent)?;
        crate::matrix::validate_ui_intent(engine, intent)?;
        crate::applications::validate_ui_intent(engine, intent)
    }
}

pub fn run() -> std::io::Result<()> {
    #[cfg(browser_preview)]
    let browser_previews = golden_core::transport::BrowserPreviews::default();
    #[cfg(native_d3d11)]
    let desktop_routes = crate::preview::browser::native_desktop::DesktopRoutes::default();
    #[cfg(native_d3d11)]
    let background_routes = desktop_routes.clone();
    #[cfg(native_d3d11)]
    let background_previews = browser_previews.clone();
    #[cfg(portable_preview)]
    let headless_previews = browser_previews.clone();
    #[cfg(browser_preview)]
    let recording_demand = crate::preview::recording::RecordingDemand::default();
    #[cfg(native_d3d11)]
    let background_recording = recording_demand.clone();
    #[cfg(portable_preview)]
    let headless_recording = recording_demand.clone();
    let config = DesktopHostConfig {
        ui_server: UiServerConfig {
            bind_addr: "127.0.0.1:7011".to_owned(),
            frontend_assets: APP_UI_ASSETS,
            #[cfg(browser_preview)]
            browser_previews: Some(browser_previews.clone()),
            ..UiServerConfig::default()
        },
        dev_server: Some(FrontendDevServerConfig {
            working_dir: concat!(env!("CARGO_MANIFEST_DIR"), "/ui"),
            npm_script: "dev",
            url: "http://127.0.0.1:5174",
        }),
    };
    let mut services = golden_core::app::HostServices::default()
        .with_extension_catalog(official_catalog::open()?)
        .with_desktop_plugin(crate::media::shader::library::plugin())
        .with_desktop_plugin(crate::media::explorer::plugin())
        .with_headless(move |runtime| {
            #[cfg(native_d3d11)]
            let web = crate::media::start_headless_web(runtime.clone())?;
            #[cfg(feature = "video-files")]
            let videos = crate::media::video::metadata::Service::start(runtime.clone())?;
            #[cfg(portable_preview)]
            let previews = crate::preview::browser::start(runtime.clone(), headless_previews, headless_recording)?;
            let applications = crate::applications::headless::HeadlessApplications::start(runtime)?;
            #[cfg(feature = "video-files")]
            let services = (applications, videos);
            #[cfg(not(feature = "video-files"))]
            let services = applications;
            #[cfg(portable_preview)]
            let services = (services, previews);
            #[cfg(native_d3d11)]
            let services = (services, web);
            Ok(services)
        });
    if let Some(updates) = updates::config() {
        services = services.with_desktop_updates(updates);
    }
    #[cfg(browser_preview)]
    let (services, start_recorder) = {
        use golden_core::application::ProductionRuntime;
        use std::sync::{Arc, OnceLock};

        let runtime = Arc::new(OnceLock::new());
        let services = services
            .with_desktop_plugin(crate::recording::desktop::plugin(runtime.clone()))
            .with_desktop_plugin(crate::media::extensions::preview_plugin(runtime.clone()));
        let recorder_demand = recording_demand.clone();
        let start = move |app: ProductionRuntime<AppNode>, audio| {
            let recorder = crate::recording::start(app.clone(), audio, recorder_demand.clone())?;
            let _ = runtime.set(app);
            Ok::<_, std::io::Error>(recorder)
        };
        (services, start)
    };
    #[cfg(native_d3d11)]
    let services = services.with_background(move |runtime| {
        let shader_authoring = crate::media::shader::service::start(runtime.clone())?;
        let recorder_audio = crate::recording::AudioHub::default();
        let recorder = start_recorder(runtime.clone(), recorder_audio.clone())?;
        let oscquery = crate::applications::oscquery::start(runtime.clone())?;
        let audio = crate::audio::start(
            runtime.clone(),
            #[cfg(feature = "video-files")]
            recorder_audio,
        )?;
        // The background service runs in both desktop and headless hosts.
        let previews =
            crate::preview::browser::start(runtime, background_previews, background_routes, background_recording)?;
        Ok((audio, previews, oscquery, recorder, shader_authoring))
    });
    #[cfg(not(native_d3d11))]
    let services = services.with_background(move |runtime| {
        let oscquery = crate::applications::oscquery::start(runtime.clone())?;
        #[cfg(portable_preview)]
        {
            let recorder_audio = crate::recording::AudioHub::default();
            let recorder = start_recorder(runtime.clone(), recorder_audio.clone())?;
            Ok((
                crate::audio::start(
                    runtime,
                    #[cfg(feature = "video-files")]
                    recorder_audio,
                )?,
                oscquery,
                recorder,
            ))
        }
        #[cfg(not(portable_preview))]
        Ok((crate::audio::start(runtime)?, oscquery))
    });
    #[cfg(native_d3d11)]
    let services = services.with_native_presentation(move |runtime| {
        crate::preview::host::presentation(runtime, browser_previews, desktop_routes, recording_demand)
    });
    #[cfg(portable_preview)]
    let services = services.with_native_presentation(move |runtime| {
        Ok(crate::preview::browser::presentation(
            runtime,
            browser_previews,
            recording_demand,
        ))
    });
    golden_core::app::run_default_with_services::<AppNode, tauri::Wry>(tauri::generate_context!(), config, services)
}

#[cfg(test)]
mod tests;
