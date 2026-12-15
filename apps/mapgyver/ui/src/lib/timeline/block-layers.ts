export const mediaLayer = 'mapgyver.sequence.media_layer';
export const audioLayer = 'mapgyver.sequence.audio_layer';
export const mediaBlock = 'mapgyver.sequence.media_block';
export const audioBlock = 'mapgyver.sequence.audio_block';
export const genericBlock = 'golden.timeline.block';
export const presetLayer = 'mapgyver.sequence.golden_preset_layer';
export const presetBlock = 'mapgyver.sequence.golden_preset_block';
const extensionPresetLayer = 'mapgyver.sequence.preset_layer';
const extensionPresetBlock = 'mapgyver.sequence.preset_block';
export const isPresetLayer = (type: string) =>
	type === presetLayer || type === extensionPresetLayer;
export const isPresetBlock = (type: string) =>
	type === presetBlock || type === extensionPresetBlock;
export const presetBlockType = (layer: string) =>
	layer === presetLayer ? presetBlock : extensionPresetBlock;

export const isFileLayer = (type: string) => type === mediaLayer || type === audioLayer;
export const isFileBlock = (type: string) => type === mediaBlock || type === audioBlock;
