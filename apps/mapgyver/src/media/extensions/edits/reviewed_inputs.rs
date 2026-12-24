use super::*;
use crate::media::extensions::{input::live_field, source_contract::Alias};
use golden_core::parameter::ParameterEventBehaviour;

pub(in crate::media) fn edit(engine: &AppEngine, request: Value) -> Result<Vec<Edit>, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Request {
        media: MediaId,
        guard: Value,
        text: BTreeMap<String, String>,
        frame_size: Option<golden_video::Extent2D>,
    }

    let request = Request::deserialize(request).map_err(|error| error.to_string())?;
    let target = target(engine, request.media)?;
    if engine.has_active_edit_session() || request.guard != target.guard {
        return Err("The captured project changed. Open generation again.".into());
    }
    let generation = target.reviewed_generation.ok_or("Missing generation declaration")?;
    let mut values = Vec::new();
    for (name, value) in request.text {
        let binding = generation
            .settings
            .iter()
            .find(|setting| setting.alias == name)
            .ok_or("Unknown generation input")?;
        let id = live_field(engine, target.root, &binding.path).ok_or("Missing generation input")?;
        let field = engine.nodes.get(id).ok_or("Missing generation input")?;
        if !field
            .engine_param_snapshot()
            .is_some_and(|p| !p.read_only && matches!(p.value, ParamValue::Str(_)))
        {
            return Err("This generation input cannot be edited as text".into());
        }
        values.push((id, ParamValue::Str(value)));
    }
    let mut edits = Vec::new();
    if !values.is_empty() {
        edits.push(Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
    if let Some(extent) = request.frame_size {
        if !generation.frame_size {
            return Err("This source does not support generation sizing".into());
        }
        edits.extend(authoring::resolution_edits(
            engine,
            request.media,
            SizePolicy::Fixed { extent },
        )?);
    }
    Ok(edits)
}

pub(super) fn describe(engine: &AppEngine, media: MediaId, target: &Target<'_>) -> Result<Value, String> {
    if engine.has_active_edit_session() {
        return Err("Finish the current edit before generating".into());
    }
    let generation = target
        .reviewed_generation
        .as_ref()
        .ok_or("Missing generation declaration")?;
    let read = |root, path: &Vec<LocalId>| {
        engine
            .nodes
            .get(live_field(engine, root, path)?)?
            .engine_param_snapshot()
            .map(|p| p.value)
    };
    let mut input = Alias::project(&generation.settings, |path| read(target.root, path))?;
    let mut text_fields = Vec::new();
    for alias in &generation.settings {
        if matches!(read(target.root, &alias.path), Some(ParamValue::Str(_))) {
            let id = live_field(engine, target.root, &alias.path).ok_or("Missing input field")?;
            let label = &engine
                .nodes
                .get(id)
                .ok_or("Missing input field")?
                .node_data()
                .meta
                .label;
            text_fields.push(json!({"key":alias.alias,"path":alias.path,"label":label}));
        }
    }
    if let Some(seq) = target.sequence {
        input["duration"] = json!(seq.compile(Vec::new())?.duration() as f64 / 1e9);
        input["fps"] = json!(seq.fps());
        let manager = seq.cue_manager_id().ok_or("Missing cue manager")?;
        let timeline = seq.timeline_binding().ok_or("Missing timeline binding")?;
        let mut cues = Vec::new();
        for cue in children(engine, manager).filter_map(|n| n.as_any().downcast_ref::<CueNode>()) {
            if cues.len() >= 1024 {
                return Err("Too many input cues".into());
            }
            let root = timeline.fields(engine, cue.id())?;
            let mut cue_fields = Alias::project(&generation.cue_fields, |path| read(root, path))?;
            let data = cue.cue();
            cue_fields["at"] = json!(data.time as f64 / 1e9);
            if generation.cue_titles {
                cue_fields["title"] = json!(cue.node_data().meta.label);
            }
            cues.push((data.time, data.id, cue_fields));
        }
        cues.sort_by_key(|(time, id, _)| (*time, *id));
        input["cues"] = json!(cues.into_iter().map(|(_, _, cue)| cue).collect::<Vec<_>>());
    }
    if generation.frame_size {
        let view = &target.graph.as_ref().ok_or("Missing review view")?.review_view;
        input["frameSize"] = json!(frame_size(engine, media, Some(view))?);
    }
    let [provider, model] = super::super::generation::destination(engine)?;
    Ok(json!({
        "guard": target.guard,
        "input": input,
        "provider": provider,
        "model": model,
        "service": generation.service,
        "textFields": text_fields,
        "reviewed": true,
        "referenceImages": generation.reference_images,
        "frameGuides": generation.frame_guides,
        "repairs": generation.repairs
    }))
}
