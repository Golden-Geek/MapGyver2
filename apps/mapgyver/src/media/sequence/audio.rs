//! Capture authored Sequence audio on the project actor. The PCM producer samples this
//! independent cursor and timing graph without querying the document or a renderer.
use crate::{
    app::{AppEngine, AppNode},
    audio::voice::Routing,
    media::{
        self, MediaSource,
        protocol::{AssetLocator, ChannelReference, MediaId, MediaKind},
    },
};
use golden_core::node::{Node, NodeId};
use golden_io::RevisionGuard;
use golden_timeline::{Block, BlockLayer, BlockSample, Cue, nodes::PlaybackCursor};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

pub(crate) struct Plan {
    pub owner: MediaId,
    pub cursor: PlaybackCursor,
    pub files: Vec<File>,
    shape: Vec<Shape>,
    tree: Input,
}

#[derive(PartialEq)]
enum Shape {
    Sequence(Uuid, u64, bool),
    Cue(Cue),
    Layer(NodeId),
    Block(Uuid, [u64; 5]),
    Composition(Uuid),
    Child(Uuid),
    File(usize),
    End,
}

pub(crate) struct File {
    pub path: Vec<Uuid>,
    pub generation: Uuid,
    pub contents: RevisionGuard,
    pub locator: AssetLocator,
    pub track: Option<usize>,
    pub routing: Routing,
    start: Duration,
    end: Option<Duration>,
}

impl File {
    pub fn same_reader(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.track == other.track
            && self.locator == other.locator
            && self.contents.is_current()
    }
    fn same(&self, other: &Self) -> bool {
        self.path == other.path
            && self.same_reader(other)
            && self.routing == other.routing
            && self.start == other.start
            && self.end == other.end
    }
    pub fn position(&self, block_time: u64) -> Option<Duration> {
        let position = self.start.checked_add(Duration::from_nanos(block_time))?;
        self.end.is_none_or(|end| position < end).then_some(position)
    }
}

enum Input {
    Silent,
    File(usize),
    Together(Vec<Input>),
    Sequence {
        duration: u64,
        looping: bool,
        layers: Vec<Layer>,
    },
}

struct Layer {
    timing: BlockLayer,
    inputs: HashMap<Uuid, Input>,
    samples: Vec<BlockSample>,
}

impl Input {
    fn visit(&mut self, time: u64, gain: f32, visit: &mut impl FnMut(usize, u64, f32)) {
        match self {
            Self::Silent => {}
            Self::File(index) => visit(*index, time, gain),
            Self::Together(children) => {
                for child in children {
                    child.visit(time, gain, visit);
                }
            }
            Self::Sequence {
                duration,
                looping,
                layers,
            } => {
                let position = if *looping {
                    time % *duration
                } else if time < *duration {
                    time
                } else {
                    return;
                };
                for layer in layers {
                    layer.timing.sample(position, &mut layer.samples);
                    for sample in &layer.samples {
                        if sample.weight > 0.0
                            && let Some(input) = layer.inputs.get_mut(&sample.id)
                        {
                            input.visit(sample.source_time, gain * sample.weight as f32, visit);
                        }
                    }
                }
            }
        }
    }
}

impl Plan {
    pub fn same_material(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.shape == other.shape
            && self.files.len() == other.files.len()
            && self.files.iter().zip(&other.files).all(|(a, b)| a.same(b))
    }
    pub fn visit(&mut self, position: u64, mut visit: impl FnMut(&File, u64, f32)) {
        let files = &self.files;
        self.tree
            .visit(position, 1.0, &mut |index, time, gain| visit(&files[index], time, gain));
    }
}

pub(crate) fn capture(engine: &AppEngine, owners: &[MediaId]) -> Result<Vec<Plan>, String> {
    let mut plans = Vec::new();
    let mut budget = 4096;
    for &owner in owners {
        let Some(id) = engine.node_id_by_uuid(owner.0) else {
            continue;
        };
        let Some(AppNode::Media(media)) = engine.nodes.get(id) else {
            continue;
        };
        if !media.node_data().effective_enabled {
            continue;
        }
        let sequence = super::sequence_node(engine, id)?;
        let Some(cursor) = sequence.playback_cursor().filter(PlaybackCursor::is_playing) else {
            continue;
        };
        let mut builder = Builder {
            engine,
            path: vec![owner.0.0],
            shape: Vec::new(),
            files: Vec::new(),
            budget: &mut budget,
        };
        for id in crate::parameters::domain_children(engine, sequence.id())? {
            if let Some(AppNode::SequenceCue(cue)) = engine.nodes.get(id)
                && cue.node_data().effective_enabled
            {
                builder.shape.push(Shape::Cue(cue.cue()));
            }
        }
        let tree = builder.sequence(id)?;
        if !builder.files.is_empty() {
            plans.push(Plan {
                owner,
                cursor,
                tree,
                shape: builder.shape,
                files: builder.files,
            });
        }
    }
    Ok(plans)
}

struct Builder<'a> {
    engine: &'a AppEngine,
    path: Vec<Uuid>,
    shape: Vec<Shape>,
    files: Vec<File>,
    budget: &'a mut usize,
}

impl Builder<'_> {
    fn sequence(&mut self, owner: NodeId) -> Result<Input, String> {
        let engine = self.engine;
        let node = super::sequence_node(engine, owner)?;
        let score = node.compile(Vec::new())?;
        self.shape.push(Shape::Sequence(
            node.node_data().meta.uuid.0,
            score.duration(),
            score.looping,
        ));
        let mut grouped = Vec::<(NodeId, Vec<(Block, Option<MediaSource>)>)>::new();
        if !super::visit_blocks(
            owner,
            |id| engine.nodes.get(id).map(|n| n as &dyn Node),
            true,
            self.budget,
            |layer, block| {
                let Some(source) = block.selection(engine)? else {
                    return Ok(());
                };
                if grouped.last().is_none_or(|(id, _)| *id != layer) {
                    grouped.push((layer, Vec::new()));
                }
                grouped
                    .last_mut()
                    .unwrap()
                    .1
                    .push((block.timing(engine)?, (!block.mute.get()).then_some(source)));
                Ok(())
            },
        )? {
            return Err("Sequence audio exceeds the playback capture budget".into());
        }
        let mut layers = Vec::new();
        for (layer, blocks) in grouped {
            self.shape.push(Shape::Layer(layer));
            let mut timing = Vec::with_capacity(blocks.len());
            let mut inputs = HashMap::new();
            for (block, source) in blocks {
                self.shape.push(Shape::Block(
                    block.id,
                    [
                        block.start,
                        block.length,
                        block.source_offset,
                        block.fade_in,
                        block.fade_out,
                    ],
                ));
                if let Some(source) = source {
                    self.path.push(block.id);
                    inputs.insert(block.id, self.source(source)?);
                    self.path.pop();
                }
                timing.push(block);
            }
            layers.push(Layer {
                timing: BlockLayer::new(timing)?,
                inputs,
                samples: Vec::new(),
            });
        }
        self.shape.push(Shape::End);
        Ok(Input::Sequence {
            duration: score.duration(),
            looping: score.looping,
            layers,
        })
    }

    fn source(&mut self, source: MediaSource) -> Result<Input, String> {
        let engine = self.engine;
        let Some(mut output) = source.capture(engine, &mut Vec::new())? else {
            return Ok(Input::Silent);
        };
        if self.path.len() > 128 {
            return Err("Sequence audio nesting exceeds the playback budget".into());
        }
        loop {
            *self.budget = self
                .budget
                .checked_sub(1)
                .ok_or("Sequence audio exceeds the playback capture budget")?;
            let Some(id) = engine.node_id_by_uuid(output.media.0) else {
                return Ok(Input::Silent);
            };
            let Some(node) = engine.nodes.get(id) else {
                return Ok(Input::Silent);
            };
            let channel = engine
                .node_id_by_uuid(output.channel.0)
                .and_then(|id| engine.nodes.get(id));
            if !media::routing_enabled(engine, node)
                || !channel.is_some_and(|channel| media::routing_enabled(engine, channel))
                || !media::visibility::exposed(engine, output)
            {
                return Ok(Input::Silent);
            }
            match node {
                AppNode::ReferenceMedia(reference) if reference.output_reference(engine) == output => {
                    let Some(next) = reference.source(engine) else {
                        return Ok(Input::Silent);
                    };
                    output = next;
                }
                AppNode::Media(media) => {
                    return match media.kind() {
                        MediaKind::Sequence => self.sequence(id),
                        MediaKind::Composition => self.composition(id),
                        MediaKind::Video => self.movie(media, output),
                        _ => Ok(Input::Silent),
                    };
                }
                _ => return Ok(Input::Silent),
            }
        }
    }

    fn composition(&mut self, owner: NodeId) -> Result<Input, String> {
        let engine = self.engine;
        let mut inputs = Vec::new();
        self.shape.push(Shape::Composition(
            engine.nodes.get(owner).unwrap().node_data().meta.uuid.0,
        ));
        for id in crate::parameters::domain_children(engine, owner)? {
            let node = engine.nodes.get(id).ok_or("missing Composition child")?;
            if !matches!(node, AppNode::Media(_) | AppNode::ReferenceMedia(_)) || !node.node_data().effective_enabled {
                continue;
            }
            let uuid = node.node_data().meta.uuid;
            let source = MediaSource {
                media: MediaId(uuid),
                channel: media::composition::children::placement(engine, id)?.output(),
            };
            self.path.push(uuid.0);
            self.shape.push(Shape::Child(uuid.0));
            inputs.push(self.source(source)?);
            self.path.pop();
        }
        self.shape.push(Shape::End);
        Ok(Input::Together(inputs))
    }

    fn movie(&mut self, media: &media::MediaNode, output: ChannelReference) -> Result<Input, String> {
        let Some(control) = media.video_control() else {
            return Ok(Input::Silent);
        };
        let Some(source) = control
            .audio_sources()
            .into_iter()
            .find(|f| f.channel == output.channel)
        else {
            return Ok(Input::Silent);
        };
        let Some(locator) = source.file else {
            return Ok(Input::Silent);
        };
        let Some(routing) = source.binding.voice.routing().filter(|r| r.enabled) else {
            return Ok(Input::Silent);
        };
        let settings = control.settings()?;
        let crop_end = settings.end_ms.map(|ms| Duration::from_secs_f64(ms / 1000.0));
        let end = crop_end.into_iter().chain(source.duration).min();
        let index = self.files.len();
        self.files.push(File {
            path: self.path.clone(),
            locator,
            routing,
            generation: source.generation,
            contents: source.contents,
            track: source.track.index(),
            start: Duration::from_secs_f64(settings.start_ms / 1000.0),
            end,
        });
        self.shape.push(Shape::File(index));
        Ok(Input::File(index))
    }
}
