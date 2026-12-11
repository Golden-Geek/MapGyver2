import type { PreviewSource } from './generated/PreviewSource';

/** Status identity is independent of property order and the channel's presentation backing. */
export function previewKey(source: PreviewSource): string {
	switch (source.kind) {
		case 'ChannelTransparency':
			return JSON.stringify(['Channel', source.reference.media, source.reference.channel]);
		case 'Channel':
		case 'MatrixPlayback':
		case 'ParticleView':
			return JSON.stringify([source.kind, source.reference.media, source.reference.channel]);
		case 'BrowserParticleView':
			return JSON.stringify([
				source.kind,
				source.reference.media,
				source.reference.channel,
				source.view
			]);
		case 'MatrixCell':
			return JSON.stringify([source.kind, source.media, source.cell]);
		case 'Screen':
			return JSON.stringify([source.kind, source.screen]);
		case 'Calibration':
			return JSON.stringify([source.kind, source.mode, source.extent.width, source.extent.height]);
	}
}
