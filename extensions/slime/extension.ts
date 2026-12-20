import { defineExtension, type PackageManifest } from '@golden/sdk';

type Field = PackageManifest['authoredTypes'][number]['fields'][number];

const settings = 'studio.slime:settings';
const gpu = { kind: 'gpu', scope: 'compute' } as const;
const unit = { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } } as const;
const angle = { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 180 } } as const;

// Reusing a declaration creates independent parameters under each folder.
const size: Field = {
	id: 'agent_size', label: 'Agent Size', required: true,
	help: 'Diameter of each deposit in pixels.',
	definition: { kind: 'parameter', default: { Float: 1 }, constraints: {
		policy: 'Reject', range: { kind: 'uniform', min: 1, max: 8 }
	} }
};
const opacity: Field = {
	id: 'agent_opacity', label: 'Agent Opacity', required: true,
	help: 'Strength of each fresh deposit. Existing trails fade according to Evaporation.',
	definition: { kind: 'parameter', default: { Float: 0.55 }, constraints: unit }
};
const speed: Field = {
	id: 'agent_speed', label: 'Agent Speed', required: true,
	help: 'Distance travelled per simulation step in pixels.',
	definition: { kind: 'parameter', default: { Float: 1.5 }, constraints: {
		policy: 'Reject', range: { kind: 'uniform', min: 0, max: 16 }
	} }
};
const sensorAngle: Field = {
	id: 'sensor_angle', label: 'Sensor Angle', required: true,
	help: 'Angle in degrees between the forward sensor and each side sensor.',
	definition: { kind: 'parameter', default: { Float: 36 }, constraints: angle }
};
const rotateAngle: Field = {
	id: 'rotate_angle', label: 'Rotate Angle', required: true,
	help: 'Turn in degrees toward the strongest sensor per step.',
	definition: { kind: 'parameter', default: { Float: 24 }, constraints: angle }
};
const distance: Field = {
	id: 'sensor_distance', label: 'Sensor Distance', required: true,
	help: 'How far ahead each sensor reads the trail and texture in pixels.',
	definition: { kind: 'parameter', default: { Float: 12 }, constraints: {
		policy: 'Reject', range: { kind: 'uniform', min: 0, max: 128 }
	} }
};
const textureColorWeight: Field = {
	id: 'texture_color_weight', label: 'Texture Color Weight', required: true,
	help: 'Mix the texture RGB into the trail color where the texture is visible.',
	definition: { kind: 'parameter', default: { Float: 0 }, constraints: unit }
};
const evaporation: Field = {
	id: 'evaporation', label: 'Evaporation', required: true,
	help: 'Fraction of the existing trail lost per step.',
	definition: { kind: 'parameter', default: { Float: 0.08 }, constraints: unit }
};
const blur: Field = {
	id: 'blur', label: 'Blur', required: true,
	help: 'Spread existing trails each step. Fresh deposits stay sharp. At 1, trails spread up to 16 pixels per axis per step.',
	definition: { kind: 'parameter', default: { Float: 0.65 }, constraints: unit }
};
const general: Field = {
	id: 'general', label: 'General', required: true,
	help: 'Controls for the whole colony and its output.',
	definition: { kind: 'folder', canBeDisabled: false, fields: [
		{
			id: 'agent_count', label: 'Agent Count', required: true,
			help: 'Number of active agents across the whole field.',
			definition: { kind: 'parameter', default: { Int: 180000 }, constraints: {
				policy: 'Reject', range: { kind: 'uniform', min: 0, max: 2000000 }
			} }
		},
		{
			id: 'background_color', label: 'Background Color', required: true,
			help: 'Global background. Set its alpha to zero to leave the space between trails transparent.',
			definition: { kind: 'parameter', default: { Color: [0, 0, 0, 0] }, constraints: { policy: 'Reject' } }
		},
		{
			id: 'additive_rendering', label: 'Additive Rendering', required: true,
			help: 'At 0 trails use alpha compositing. At 1 overlapping agents build up light toward white.',
			definition: { kind: 'parameter', default: { Float: 0 }, constraints: unit }
		}
	] }
};
const main: Field = {
	id: 'main', label: 'Main', required: true,
	help: 'Used without an input or where texture influence is zero.',
	definition: { kind: 'folder', canBeDisabled: false, fields: [
		size, opacity,
		{
			id: 'color', label: 'Color', required: true, help: 'Base trail color and alpha.',
			definition: { kind: 'parameter', default: { Color: [0.12, 1, 0.68, 1] }, constraints: { policy: 'Reject' } }
		},
		speed, sensorAngle, rotateAngle, distance, evaporation, blur
	] }
};
const influence: Field = {
	id: 'influence', label: 'Texture Influence', required: true,
	help: 'Higher luminance or alpha blends toward these settings.',
	definition: { kind: 'folder', canBeDisabled: false, fields: [
		{
			id: 'texture', label: 'Texture', required: true, help: 'Choose a media or channel to guide the colony.',
			definition: {
				kind: 'parameter', default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } },
				constraints: { policy: 'Reject', reference: {
					root: 'EngineRoot', target_kind: 'AnyNode',
					allowed_node_types: ['mapgyver.media', 'mapgyver.media.reference', 'mapgyver.media.channel']
				} }
			}
		},
		{
			id: 'mode', label: 'Influence Mode', required: true, help: 'Read brightness or opacity from the texture.',
			definition: { kind: 'parameter', default: { Enum: 'Luminance' }, constraints: {
				policy: 'Reject', enum_options: [
					{ variant_id: 'luminance', label: 'Luminance', value: { Enum: 'Luminance' } },
					{ variant_id: 'alpha', label: 'Alpha', value: { Enum: 'Alpha' } }
				]
			} }
		},
		{
			id: 'weight', label: 'Weight', required: true,
			help: 'Master texture strength. Zero uses only Main and ignores texture coloring and paths.',
			definition: { kind: 'parameter', default: { Float: 1 }, constraints: unit }
		},
		{
			id: 'path_weight', label: 'Path Weight', required: true,
			help: 'Steer by trails at 0 or follow brighter or more opaque paths at 1. Flat areas keep trail steering.',
			definition: { kind: 'parameter', default: { Float: 0.4 }, constraints: unit }
		},
		size, opacity,
		{
			id: 'color', label: 'Color', required: true, help: 'Trail color and alpha at full texture influence.',
			definition: { kind: 'parameter', default: { Color: [1, 0.36, 0.07, 1] }, constraints: { policy: 'Reject' } }
		},
		textureColorWeight, speed, sensorAngle, rotateAngle, distance, evaporation, blur
	] }
};

export default defineExtension({
	id: 'studio.slime',
	name: 'Slime',
	version: '1.1.1',
	description: 'Add Slime from Generators. Agents follow and reinforce their own trails at the media resolution. Choose a texture to steer them and blend between two sets of controls using luminance or alpha.',
	presentation: {
		author: 'MapGyver',
		summary: 'Grow branching mycelium with up to two million GPU agents.',
		tags: ['Slime', 'Mycelium', 'Physarum', 'Simulation', 'Generator'],
		website: 'https://github.com/Golden-Geek/MapGyver2',
		icon: 'assets/icon.png',
		screenshots: [
			{ path: 'assets/blue-glow.jpg', caption: 'Overlapping blue trails build toward white at full additive strength.' },
			{ path: 'assets/trails.jpg', caption: 'Mint green trails form a mesh as agents follow their neighbors.' }
		]
	},
	assets: ['slime.json', 'slime.wgsl', 'assets/trails.jpg', 'assets/blue-glow.jpg', 'assets/icon.png'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 0 },
		{ id: 'golden.video.compute', major: 1, minMinor: 2 }
	],
	permissions: [{ kind: 'gpu', scope: 'compute', required: true }],
	authoredTypes: [{
		id: settings, schema: 2, label: 'Slime', help: 'Control the colony and its trails.', fields: [general, main, influence]
	}],
	contributes: [
		{
			id: 'slime', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
			data: { label: 'Slime', category: 'generators', icon: 'media', output: 'gpu-field', renderer: 'simulation', settings }
		},
		{
			id: 'simulation', contract: 'golden.video.compute', major: 1, kind: 'contribute',
			execution: 'video', permissions: [gpu], data: { program: 'slime.json' }
		}
	]
});
