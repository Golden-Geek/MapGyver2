use golden_timeline::{
    Block,
    nodes::{PlaybackCursor, SequenceNode},
};
use std::{sync::Arc, time::Instant};

/// A playing Sequence and the retained block path that supplies its local time.
pub(in crate::media) struct LiveSequence {
    position: Position,
    fps: u32,
    root_fps: u32,
}

enum Position {
    Transport(PlaybackCursor),
    Block {
        parent: Arc<LiveBlock>,
        duration: u64,
        looping: bool,
    },
}

pub(in crate::media) struct LiveBlock {
    sequence: Arc<LiveSequence>,
    timing: Block,
}

impl LiveSequence {
    pub(in crate::media::sequence) fn playing(timeline: &SequenceNode) -> Option<Self> {
        let cursor = timeline.playback_cursor().filter(PlaybackCursor::is_playing)?;
        let fps = timeline.fps();
        Some(Self {
            position: Position::Transport(cursor),
            fps,
            root_fps: fps,
        })
    }

    pub(in crate::media) fn nested(timeline: &SequenceNode, parent: Arc<LiveBlock>) -> Result<Self, String> {
        let score = timeline.compile(Vec::new())?;
        Ok(Self {
            fps: timeline.fps(),
            root_fps: parent.sequence.root_fps,
            position: Position::Block {
                parent,
                duration: score.duration(),
                looping: score.looping,
            },
        })
    }

    pub(in crate::media::sequence) fn block(self: &Arc<Self>, timing: Block) -> Arc<LiveBlock> {
        Arc::new(LiveBlock {
            sequence: self.clone(),
            timing,
        })
    }

    pub(in crate::media) fn root_fps(&self) -> u32 {
        self.root_fps
    }

    pub(in crate::media) fn shares_path(&self, other: &Self) -> bool {
        matches!((&self.position, &other.position),
            (Position::Block { parent: a, .. }, Position::Block { parent: b, .. }) if Arc::ptr_eq(a, b))
    }

    pub(in crate::media) fn sample_at(&self, instant: Instant) -> Option<u64> {
        let position = match &self.position {
            Position::Transport(cursor) => cursor.clone().sample_at(instant).ok()?,
            Position::Block {
                parent,
                duration,
                looping,
            } => {
                let position = parent.sample_at(instant)?;
                if *looping {
                    position % duration
                } else {
                    position.min(*duration)
                }
            }
        };
        // Frame boundaries are expressed as integer nanoseconds, rounded to the closest ns.
        let fps = u128::from(self.fps);
        let frame = (u128::from(position) * fps + fps / 2) / 1_000_000_000;
        Some(((frame * 1_000_000_000 + fps / 2) / fps) as u64)
    }

    pub(in crate::media) fn retained_bytes(&self) -> usize {
        match &self.position {
            Position::Transport(_) => size_of::<Self>(),
            Position::Block { parent, .. } => {
                size_of::<Self>() + size_of::<LiveBlock>() + parent.sequence.retained_bytes()
            }
        }
    }
}

impl LiveBlock {
    fn sample_at(&self, instant: Instant) -> Option<u64> {
        // The composition replaces this block at the cut. Until its next plan
        // arrives, hold the edge of the captured block instead of sampling past it.
        let position = self.sequence.sample_at(instant)?;
        let elapsed = position.saturating_sub(self.timing.start).min(self.timing.length - 1);
        Some(self.timing.source_offset + elapsed)
    }
}
