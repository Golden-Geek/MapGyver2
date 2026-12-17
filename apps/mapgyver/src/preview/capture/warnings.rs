use crate::media::{
    CapturedChannels,
    protocol::{ChannelSource, ShaderInput, WebSource},
    rendering::PreparedChannel,
    resolution::ChannelAvailability,
};

/// Runtime failures go to the preview's warning slot. Pending work and intentional disablement
/// stay informational, even while the preview holds on to pixels from the previous source.
pub(super) fn channel(
    capture: &CapturedChannels,
    prepared: &[PreparedChannel],
    channel: &PreparedChannel,
) -> (Option<String>, Option<String>) {
    use ChannelAvailability::{Disabled, Incompatible, Missing, Ready, Unavailable, Unconfigured};
    use ChannelSource::*;

    let availability = channel.resolution.availability;
    if availability == Disabled {
        return (None, Some("This media is disabled.".into()));
    }
    let diagnostic_source = capture.diagnostic_source(channel.reference);
    let source = diagnostic_source.map(|(_, source)| source);
    let input = diagnostic_source
        .and_then(|(reference, _)| prepared.iter().find(|input| input.reference == reference))
        .unwrap_or(channel);
    if let Some(error) = &input.extension_failure {
        return (Some(error.to_string()), None);
    }
    if matches!(source, Some(Video { .. }))
        && let Some(video) = capture.video_source_status(channel.reference)
        && let Some(message) = video.preview_message()
    {
        if video.error.is_some() || availability == Unconfigured {
            return (Some(message), None);
        }
        return (None, Some(message));
    }
    #[cfg(all(windows, feature = "native-video"))]
    if let Some(pending) = input.shader_pending {
        use crate::media::rendering::ShaderPending;
        let message = match pending {
            ShaderPending::Reading => "Reading shader file…",
            ShaderPending::Compiling => "Compiling shader…",
        };
        return (None, Some(message.into()));
    }
    if let Some(error) = input.picture_failure {
        use golden_assets::PreparationFailure;
        let warning = match error {
            PreparationFailure::Missing => "Picture file not found. Check its location in the Inspector.".into(),
            PreparationFailure::Decode => {
                "The Picture could not be decoded. Check its format or replace the file.".into()
            }
            _ => format!("Could not load the Picture. {error}."),
        };
        return (Some(warning), None);
    }
    if let Some(Web { input: web, .. }) = source
        && matches!(availability, Unavailable | Ready)
    {
        #[cfg(web_runtime)]
        {
            use crate::media::WebPreviewState;
            match capture.web_preview_state(input.reference, web) {
                Some(WebPreviewState::Failed(message)) => return (Some(message), None),
                Some(WebPreviewState::Loading) => return (None, Some("Loading Web page…".into())),
                None if availability == Unavailable => return (None, Some("Starting Web preview…".into())),
                None => {}
            }
        }
        #[cfg(not(web_runtime))]
        {
            let _ = web;
            return (Some("Web playback is not supported on this build.".into()), None);
        }
    }
    let warning = match (availability, source) {
        (Ready, _) if channel.preview_waiting => "No active input can render yet. Check the source media.",
        (Ready, _) => return (None, None),
        (Missing, Some(Shader { .. })) => "Shader file not found. Check its location in the Inspector.",
        (Missing, _) => "The source media or channel is missing. Choose an existing source in the Inspector.",
        (
            Unconfigured,
            Some(Web {
                input: WebSource::Url { .. },
                ..
            }),
        ) => "Enter a Web URL in the Inspector.",
        (
            Unconfigured,
            Some(Web {
                input: WebSource::LocalHtml { .. },
                ..
            }),
        ) => "Choose a local HTML file in the Inspector.",
        (Unconfigured, Some(Picture { .. })) => "Choose a Picture file in the Inspector.",
        (Unconfigured, Some(Video { .. })) => "Choose a Video file in the Inspector.",
        (Unconfigured, Some(Webcam { .. })) => "Choose a Webcam device in the Inspector.",
        (
            Unconfigured,
            Some(Shader {
                input: ShaderInput::File { .. },
                ..
            }),
        ) => "Choose a shader file in the Inspector.",
        (Unconfigured, Some(Shader { .. })) => "Enter shader code in the Inspector.",
        (Unconfigured, Some(Spout { .. } | Ndi { .. } | Omt { .. })) => "Choose an active sender in the Inspector.",
        (Unconfigured, _) => "No source is configured. Check the Inspector.",
        (Unavailable, Some(Webcam { .. })) => "No frames from the selected Webcam. Check the device and mode.",
        (Unavailable, Some(KinectV2 { .. })) => "No frames from Kinect v2. Check the sensor connection and runtime.",
        (Unavailable, Some(Spout { .. })) => {
            "No frames from the selected Spout sender. Check that it is running on the same GPU."
        }
        (Unavailable, Some(Ndi { .. })) => {
            "No frames from the selected NDI sender. Check the sender, network, and NDI runtime."
        }
        (Unavailable, Some(Omt { .. })) => {
            "No frames from the selected OMT sender. Check the sender, network, and OMT runtime."
        }
        (Unavailable, Some(Picture { .. })) => return (None, Some("Loading Picture…".into())),
        (Unavailable, Some(Shader { .. } | ParticleSystem)) => {
            "This renderer cannot render the selected media. Check the Logger for details."
        }
        (Unavailable, _) => "This media is not producing frames. Check the source and the Logger.",
        (Incompatible, Some(Shader { .. })) => {
            "The shader could not render. Open its warning in the Inspector for details."
        }
        (Incompatible, _) => "The source format or resolution is incompatible with this channel.",
        (Disabled, _) => unreachable!(),
    };
    (Some(warning.into()), None)
}
