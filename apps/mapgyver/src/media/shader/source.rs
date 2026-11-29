use std::{io::Read, num::NonZeroUsize, sync::Arc};

use golden_assets::{AssetDecoder, AssetInput, PreparationFailure, PreparationLimits};
use golden_video::shader::MAX_SOURCE_BYTES;

pub(in crate::media) struct ReadSource;

pub(in crate::media) fn limits() -> PreparationLimits {
    PreparationLimits {
        max_source_bytes: MAX_SOURCE_BYTES as u64,
        max_decode_bytes: NonZeroUsize::new(MAX_SOURCE_BYTES * 3).unwrap(),
        ..Default::default()
    }
}

impl AssetDecoder for ReadSource {
    type Output = Arc<str>;

    fn decode(&mut self, input: &mut AssetInput, maximum_bytes: usize) -> Result<Self::Output, PreparationFailure> {
        let length = input.length() as usize;
        if length.saturating_mul(2) > maximum_bytes {
            return Err(PreparationFailure::SourceTooLarge);
        }
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes).map_err(PreparationFailure::from)?;
        let text = String::from_utf8(bytes).map_err(|_| PreparationFailure::Decode)?;
        super::validate_code(&text).map_err(|_| PreparationFailure::Decode)?;
        Ok(Arc::from(text))
    }

    fn retained_bytes(&self, value: &Self::Output) -> usize {
        value.len()
    }
}
