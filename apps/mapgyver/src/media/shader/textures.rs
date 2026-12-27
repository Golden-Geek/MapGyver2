//! Inspector presentation for the existing, index-addressed Media texture bindings.
use std::collections::{BTreeMap, HashSet};

use golden_core::{
    node::{NodeId, NodeMetaPatch},
    process_ctx::ProcessCtx,
};
use golden_video::shader::{FragmentFormat, TEXTURE_INPUTS};
use serde_json::Value;

pub(super) const FOLDER: &str = "parameters/shader_textures";
const CHANNELS: [&str; TEXTURE_INPUTS] = ["iChannel0", "iChannel1", "iChannel2", "iChannel3"];

#[derive(Default)]
pub(super) struct Input {
    label: Option<String>,
    used: bool,
}

fn isf_header(code: &str) -> Option<Value> {
    serde_json::from_str(golden_video::shader::isf_metadata(code).ok()?).ok()
}

fn isf_images(header: &Value) -> impl Iterator<Item = &Value> {
    header
        .get("INPUTS")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|input| input.get("TYPE").and_then(Value::as_str) == Some("image"))
}

pub(in crate::media) fn has_isf_image_input(code: &str) -> bool {
    isf_header(code).is_some_and(|header| isf_images(&header).next().is_some())
}

pub(super) fn isf_inputs(code: &str) -> [Input; TEXTURE_INPUTS] {
    let mut inputs = <[Input; TEXTURE_INPUTS]>::default();
    let Some(header) = isf_header(code) else {
        return inputs;
    };
    for (out, input) in inputs.iter_mut().zip(isf_images(&header)) {
        *out = Input {
            used: true,
            label: ["LABEL", "NAME"]
                .into_iter()
                .filter_map(|field| input.get(field).and_then(Value::as_str))
                .find_map(friendly_name),
        };
    }
    inputs
}

#[derive(Default)]
pub(super) struct Annotations {
    pub labels: BTreeMap<String, String>,
    aliases: [Option<String>; TEXTURE_INPUTS],
}

impl Annotations {
    pub(super) fn read(format: FragmentFormat, code: &str) -> Self {
        let mut annotations = Self::default();
        let code = code.trim_start_matches('\u{feff}').trim_start();
        let legacy = (format == FragmentFormat::ShaderToy && code.starts_with(['{', '[']))
            .then(|| golden_video::shader::shader_toy_glsl(code).ok())
            .flatten();
        let mut buffers = [false; TEXTURE_INPUTS];
        for line in legacy.as_deref().unwrap_or(code).lines().map(str::trim_start) {
            if format == FragmentFormat::ShaderToy
                && let Some(metadata) = line.strip_prefix("// @shadertoy-pass ")
                && let Ok(pass) = serde_json::from_str::<Value>(metadata)
            {
                buffers.fill(false);
                for input in pass.get("inputs").and_then(Value::as_array).into_iter().flatten() {
                    if input.get("ctype").and_then(Value::as_str) == Some("buffer")
                        && let Some(slot) = input.get("channel").and_then(Value::as_u64)
                        && let Some(buffer) = buffers.get_mut(slot as usize)
                    {
                        *buffer = true;
                    }
                }
            }
            annotations.collect(format, line, buffers);
        }
        annotations
    }

    fn collect(&mut self, format: FragmentFormat, line: &str, buffers: [bool; TEXTURE_INPUTS]) {
        let slot_index = |name| {
            CHANNELS.iter().position(|channel| *channel == name).or_else(|| {
                if format != FragmentFormat::ShaderToy {
                    return None;
                }
                match name {
                    "iTexture" | "iTexture0" => Some(0),
                    "iTexture1" => Some(1),
                    "iTexture2" => Some(2),
                    "iTexture3" => Some(3),
                    _ => None,
                }
            })
        };
        if let Some((name, label)) = line
            .strip_prefix("// @label ")
            .and_then(|annotation| annotation.trim().split_once(char::is_whitespace))
        {
            if let Some(slot) = slot_index(name) {
                if !buffers[slot] {
                    self.labels
                        .entry(CHANNELS[slot].into())
                        .or_insert_with(|| label.trim().to_owned());
                }
            } else {
                self.labels
                    .entry(name.to_owned())
                    .or_insert_with(|| label.trim().to_owned());
            }
        }
        let Some(directive) = line.strip_prefix("#define ").or_else(|| line.strip_prefix("#define\t")) else {
            return;
        };
        let mut parts = directive
            .split_once("//")
            .map_or(directive, |(code, _)| code)
            .split_whitespace();
        if let (Some(name), Some(channel), None) = (parts.next(), parts.next(), parts.next())
            && let Some(slot) = slot_index(channel)
            && !buffers[slot]
            && slot_index(name).is_none()
            && name
                .as_bytes()
                .first()
                .is_some_and(|first| first.is_ascii_alphabetic() || *first == b'_')
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.aliases[slot].get_or_insert_with(|| name.to_owned());
        }
    }

    pub(super) fn texture_inputs(&self, names: [Option<String>; TEXTURE_INPUTS]) -> [Input; TEXTURE_INPUTS] {
        std::array::from_fn(|slot| Input {
            used: names[slot].is_some(),
            label: self
                .labels
                .get(names[slot].as_deref().unwrap_or(CHANNELS[slot]))
                .and_then(|label| friendly_name(label))
                .or_else(|| {
                    if let Some(name) = names[slot].as_deref().filter(|name| *name != CHANNELS[slot]) {
                        return friendly_name(name);
                    }
                    let alias = self.aliases[slot].as_deref()?;
                    self.labels
                        .get(alias)
                        .and_then(|label| friendly_name(label))
                        .or_else(|| friendly_name(alias))
                }),
        })
    }
}

fn friendly_name(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return None;
    }
    let characters: Vec<_> = value.chars().collect();
    let mut words = String::new();
    let mut first = true;
    for (index, &character) in characters.iter().enumerate() {
        if character == '_' || character == '-' || character.is_whitespace() {
            first = true;
            continue;
        }
        let boundary = index.checked_sub(1).is_some_and(|previous| {
            let previous = characters[previous];
            (character.is_uppercase()
                && (previous.is_lowercase()
                    || (previous.is_uppercase() && characters.get(index + 1).is_some_and(|next| next.is_lowercase()))))
                || (previous.is_alphanumeric()
                    && character.is_alphanumeric()
                    && previous.is_ascii_digit() != character.is_ascii_digit())
        });
        if first || boundary {
            if !words.is_empty() {
                words.push(' ');
            }
            words.extend(character.to_uppercase());
        } else {
            words.push(character);
        }
        first = false;
    }
    (!words.is_empty() && words.len() <= 128).then_some(words)
}

pub(in crate::media) fn sync(
    ctx: &mut ProcessCtx,
    channel: NodeId,
    slots: [NodeId; TEXTURE_INPUTS],
    declarations: Option<&super::Declarations>,
) -> bool {
    let Some(tree) = ctx.tree_snapshot() else { return true };
    let defaults: [_; TEXTURE_INPUTS] = std::array::from_fn(|slot| format!("Texture {slot}"));
    let mut used = HashSet::new();
    let mut edits = Vec::new();
    let mut pending = false;
    let inputs = declarations.map(|declarations| &declarations.textures);
    for (slot, node) in slots.into_iter().enumerate() {
        let Some(existing) = tree.node(node) else {
            pending = true;
            continue;
        };
        let input = inputs.map(|inputs| &inputs[slot]);
        let base = input
            .and_then(|input| input.label.as_deref())
            .filter(|name| !defaults.iter().any(|default| name == default))
            .unwrap_or(&defaults[slot]);
        let mut label = base.to_owned();
        let mut suffix = 2;
        while !used.insert(label.clone()) {
            label = format!("{base} {suffix}");
            suffix += 1;
        }
        let mut presentation = existing.presentation.clone();
        presentation.show_in_inspector_content = input.is_some_and(|input| input.used);
        let patch = NodeMetaPatch {
            label: (existing.label != label).then_some(label),
            presentation: (existing.presentation != presentation).then_some(presentation),
            ..Default::default()
        };
        if patch.label.is_some() || patch.presentation.is_some() {
            edits.push((node, patch));
        }
    }
    if let Some(folder) = tree
        .find_child_by_decl_id(channel, "parameters")
        .and_then(|parent| tree.find_child_by_decl_id(parent, FOLDER))
        .and_then(|id| tree.node(id))
    {
        let mut presentation = folder.presentation.clone();
        presentation.default_color = Some(crate::parameters::folder_colors::SHADER_TEXTURES);
        presentation.show_in_inspector_content = inputs.is_some_and(|inputs| inputs.iter().any(|input| input.used));
        if presentation != folder.presentation {
            edits.push((
                folder.id,
                NodeMetaPatch {
                    presentation: Some(presentation),
                    ..Default::default()
                },
            ));
        }
    } else {
        pending = true;
    }
    for (node, patch) in edits {
        ctx.patch_node_meta(node, patch);
    }
    pending
}
