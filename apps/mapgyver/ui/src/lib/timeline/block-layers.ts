export const mediaLayer = 'mapgyver.sequence.media_layer';
export const audioLayer = 'mapgyver.sequence.audio_layer';
export const mediaBlock = 'mapgyver.sequence.media_block';
export const audioBlock = 'mapgyver.sequence.audio_block';
export const genericBlock = 'golden.timeline.block';
export const presetLayer = 'mapgyver.sequence.preset_layer';
export const presetBlock = 'mapgyver.sequence.preset_block';

export const isFileLayer = (type: string) => type === mediaLayer || type === audioLayer;
export const isFileBlock = (type: string) => type === mediaBlock || type === audioBlock;
