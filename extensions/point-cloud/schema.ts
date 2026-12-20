import type { PackageManifest } from '@golden/sdk';
import { writeFileSync } from 'node:fs';
import { noise } from './noise.ts';
type Field = PackageManifest['authoredTypes'][number]['fields'][number];
type Definition = Extract<Field['definition'], { kind: 'parameter' }>;
const settings = 'studio.point-cloud:settings';
const gpu = { kind: 'gpu', scope: 'sprites' } as const;
function field(
	id: string,
	label: string,
	value: Definition['default'],
	help: string,
	extra: Partial<Definition['constraints']> = {}
): Field {
	return {
		id,
		label,
		help,
		required: true,
		definition: { kind: 'parameter', default: value, constraints: { policy: 'Reject', ...extra } }
	};
}
function number(id: string, label: string, v: number, help: string, min?: number, max?: number) {
	return field(
		id,
		label,
		{ Float: v },
		help,
		min === undefined ? {} : { range: { kind: 'uniform', min, max } }
	);
}
const vector = (
	id: string,
	label: string,
	help: string,
	Vec3: [number, number, number] = [0, 0, 0]
) => field(id, label, { Vec3 }, help);
const mode = (id: string, label: string, options: string[], help: string) =>
	field(id, label, { Enum: options[0] }, help, {
		enum_options: options.map((name) => ({
			variant_id: name.toLowerCase(),
			label: name,
			value: { Enum: name }
		}))
	});
const folder = (
	id: string,
	label: string,
	help: string,
	fields: Field[],
	canBeDisabled = false
): Field => ({
	id,
	label,
	help,
	required: true,
	definition: { kind: 'folder', canBeDisabled, fields }
});
const coloring = ['RGB', 'Height', 'Intensity', 'Classification', 'White'];
const unitFactors = { m: 1, cm: 100, mm: 1000 };
const imports = ['las', 'ply', 'pts', 'xyz', 'xyzrgb', 'csv', 'txt', 'laz', 'pcd', 'e57'];
const cloud = folder('cloud', 'Cloud', 'Source geometry, placement and output point rendering.', [
	folder('source', 'Source', 'Choose a scan, its unit multiplier and the streaming budget.', [
		field(
			'metadata',
			'Point Cloud File',
			{ File: '' },
			'Choose Potree 2 metadata.json or a raw scan. Raw files are indexed in the local scene cache.',
			{ file: { allowed_extensions: ['json', ...imports] } }
		),
		mode(
			'unit',
			'Unit',
			Object.keys(unitFactors),
			'Multiply centered source coordinates by 1 for m, 100 for cm or 1000 for mm before applying Scale.'
		),
		field(
			'budget',
			'Point Budget',
			{ Int: 800000 },
			'Maximum number of records selected for output. Lower this to reduce decoding and drawing cost.',
			{ range: { kind: 'uniform', min: 10000, max: 1048576 } }
		),
		number(
			'detail',
			'Spacing in Pixels',
			1,
			'Request finer blocks when projected sample spacing exceeds this value. Smaller values request more detail.',
			0.001
		),
		number(
			'margin',
			'Displacement Margin (m)',
			2,
			'Extra padding around blocks when testing visibility. Raise this for large modifier displacements.',
			0
		)
	]),
	folder('transform', 'Transform', 'Place the centered scan in world space.', [
		vector('position', 'Position (m)', 'World coordinates of the center of the cloud.'),
		vector(
			'rotation',
			'Rotation',
			'Rotate the cloud around its center in degrees. Use -90 on X for Z-up scans.'
		),
		vector(
			'scale',
			'Scale',
			'Multiply each axis after converting units. Use 1 for the original dimension.',
			[1, 1, 1]
		)
	]),
	folder('appearance', 'Appearance', 'Point shading, sizing and streaming transitions.', [
		mode(
			'shape',
			'Shape',
			['Disc', 'Soft', 'Square'],
			'Use round points, feathered spots or square pixels.'
		),
		mode(
			'blend',
			'Blend',
			['Alpha', 'Additive', 'Screen'],
			'Choose how overlapping points combine.'
		),
		mode(
			'coloring',
			'Color',
			coloring,
			'Use stored RGB, a height ramp, intensity, classification or solid white.'
		),
		field(
			'tint',
			'Tint',
			{ Color: [1, 1, 1, 1] },
			'Multiply the point color and alpha by this tint.'
		),
		number(
			'size',
			'Point Size (px)',
			2,
			'Diameter at the camera. With Far Size disabled this is the diameter at all depths.',
			0.001
		),
		folder(
			'far',
			'Far Size',
			'Interpolate linearly from Point Size at the camera to the selected diameter at the far clip plane.',
			[
				number(
					'far_size',
					'Size (px)',
					0.5,
					'Diameter at the far clipping distance, in output pixels. Set zero for a taper to zero.',
					0
				)
			],
			true
		),
		number(
			'feather',
			'Soft Edge',
			0.1,
			'Fraction of each disc that fades to transparent at its edge.',
			0,
			1
		),
		number(
			'opacity',
			'Opacity',
			1,
			'Multiply point opacity after near, far and streaming fades.',
			0,
			1
		),
		number('gain', 'Color Boost', 1, 'Multiply RGB brightness before blending.', 0),
		number(
			'fade_in',
			'Block Fade-In (s)',
			0.32,
			'Duration of the fade for each point added to the visible set. Zero reveals it immediately after its delay.',
			0
		),
		number(
			'stagger',
			'Point Stagger (s)',
			0.22,
			'Spread individual fade starts across this time interval as new blocks appear.',
			0
		)
	])
]);
const camera = folder('camera', 'Output Camera', 'Camera used to render the output channel.', [
	folder('transform', 'Transform', 'Move and aim the output camera.', [
		vector('eye', 'Position (m)', 'World coordinates of the camera eye.', [0, 400, 900]),
		vector('target', 'Target (m)', 'World position the camera looks at.'),
		number('roll', 'Roll', 0, 'Rotate the image about the optical axis in degrees.')
	]),
	folder('lens', 'Lens', 'Choose the lens projection and visible depth interval.', [
		mode(
			'projection',
			'Projection',
			['Perspective', 'Orthographic', 'Cylinder', 'Dome', 'Equirectangular'],
			'Project the scene through a perspective, parallel or panoramic lens.'
		),
		number('fov', 'Vertical FOV', 55, 'Vertical angle of view in degrees.', 1, 179),
		number(
			'span',
			'Orthographic Height (m)',
			1100,
			'World height visible through the orthographic lens.',
			0.0001
		),
		number(
			'near',
			'Near (m)',
			0.1,
			'Reject points closer than this depth. Keep it below Far.',
			0.0001
		),
		number(
			'near_fade',
			'Near Fade (m)',
			0.5,
			'Fade in from the near plane over this distance. Zero gives a hard cut.',
			0
		),
		number(
			'far',
			'Far (m)',
			5000,
			'Reject points beyond this depth and use the distance for Far Size.',
			0.0001
		),
		number(
			'far_fade',
			'Far Fade (m)',
			20,
			'Fade out over the last part of the viewing range. Zero gives a hard cut.',
			0
		)
	]),
	folder(
		'focus',
		'Depth of Field',
		'Defocus points outside the sharp depth range. Disable to bypass lens blur.',
		[
			number(
				'distance',
				'Focus Distance (m)',
				1000,
				'Camera depth at the center of the sharp interval.',
				0
			),
			number(
				'range',
				'Focus Range (m)',
				1,
				'Distance on either side of focus that remains sharp.',
				0
			),
			number(
				'blur',
				'Max Blur (px)',
				0,
				'Controls how far a defocused point expands in pixels.',
				0
			),
			mode('aperture', 'Style', ['Soft', 'Bokeh'], 'Select a soft blur or a harder aperture disc.'),
			number(
				'brightness',
				'Blur Brightness',
				1,
				'Compensate for lost brightness when a point spreads over more pixels.',
				0
			)
		],
		true
	)
]);
const preview = folder(
	'preview',
	'Preview',
	'Adjust the independent whole-cloud sample in the 3D editor.',
	[
		field(
			'preview_count',
			'Point Count',
			{ Int: 60000 },
			'Maximum draft points. A representative subset remains visible while you edit the output camera.',
			{ range: { kind: 'uniform', min: 1, max: 131072 } }
		),
		number(
			'preview_size',
			'Point Size (px)',
			2.5,
			'Diameter of each point in the editor draft.',
			0.01
		),
		number('preview_opacity', 'Opacity', 1, 'Transparency of the preview points only.', 0, 1),
		number('preview_gain', 'Brightness', 1, 'Multiply the sampled point colors in the draft.', 0),
		number(
			'preview_floor',
			'Shadow Lift',
			0.08,
			'Minimum visible brightness for dark points in the editor.',
			0,
			1
		)
	]
);

const speed = number(
	'speed',
	'Speed',
	1,
	'Rate of the local animation clock. Zero pauses, negative values reverse, and changes preserve phase.'
);
const rotation = vector(
	'rotation',
	'Rotation',
	'Rotate the local Y axis in degrees to orient the effect.'
);
const strength = (label: string, help: string) => number('amount', label, 1, help);
const frequency = number(
	'frequency',
	'Frequency',
	0.2,
	'Spatial rate per meter. Larger values produce smaller features.',
	0
);
const custom = field(
	'code',
	'Custom GLSL',
	{ Str: 'p += axis * (amount+react) * sin(length(p-center)*frequency-time);' },
	'Edit the world-space vertex function body in the 3D editor. The last linked shader is retained after a compile error.'
);
const modifierTypes: {
	label: string;
	path: string;
	bindings: Record<string, string>;
	programs: Record<string, string>;
	helpers: string;
}[] = [];
function modifier(
	id: string,
	label: string,
	help: string,
	controls: Field[],
	programs: Record<string, string> = {},
	helpers = ''
): Field {
	const fields = [
		field('active', 'Active', { Bool: true }, 'Include this modifier in the ordered shader chain.'),
		field(
			'order',
			'Order',
			{ Int: 0 },
			'Lower orders run first. Each modifier receives the result of earlier modifiers.'
		),
		field(
			'global',
			'Global',
			{ Bool: false },
			'Apply to the entire cloud. Disable for a spherical region around Center.'
		),
		vector(
			'position',
			'Center (m)',
			'World origin of this modifier and center of its local influence.'
		),
		number(
			'radius',
			'Radius (m)',
			50,
			'Outer radius of the local region. Ignored in Global mode.',
			0.0001
		),
		number(
			'falloff',
			'Edge Falloff',
			0.5,
			'Fraction of the radius occupied by the transition from full influence to zero.',
			0,
			1
		),
		{
			id: 'curve',
			label: 'Falloff Curve',
			help: 'Edit influence (Y) from the outer boundary to the inner edge (X). Disable for smoothstep.',
			required: true,
			definition: { kind: 'curve', canBeDisabled: true, enabled: false }
		} satisfies Field,
		...controls
	];
	const bindings = Object.fromEntries(fields.map((f) => [f.id, f.id]));
	modifierTypes.push({ label, path: 'modifiers/' + id, bindings, programs, helpers });
	return {
		id,
		label,
		help,
		required: true,
		definition: { kind: 'collection', minRows: 0, maxRows: 16, fields }
	};
}
const modifiers = folder(
	'modifiers',
	'Modifiers',
	'Create up to 16 active world-space effects. Order controls the evaluation sequence.',
	[
		modifier(
			'wave',
			'Wave',
			'Oscillate points along a rotated axis.',
			[
				rotation,
				strength('Amplitude (m)', 'Maximum signed displacement of the wave.'),
				frequency,
				speed
			],
			{ default: 'p += axis * amount * sin(dot(p-center,vec3(.7,.2,.5))*frequency-time);' }
		),
		modifier(
			'attraction',
			'Attraction',
			'Move points toward or away from a center.',
			[
				strength(
					'Pull (m)',
					'Positive pulls inward without crossing the center. Negative pushes outward.'
				)
			],
			{ default: 'vec3 d=center-p; float r=length(d); p+=d*min(amount,r)/max(r,.00001);' }
		),
		modifier(
			'vortex',
			'Vortex',
			'Rotate points around a local axis.',
			[
				rotation,
				number(
					'amount',
					'Angle',
					45,
					'Maximum twist in degrees. Negative values reverse the rotation.'
				),
				speed
			],
			{
				default:
					'vec3 d=p-center; float a=radians(amount)*sin(time); p=center+d*cos(a)+cross(axis,d)*sin(a)+axis*dot(axis,d)*(1.0-cos(a));'
			}
		),
		modifier(
			'scatter',
			'Scatter',
			'Displace each point by a stable pseudo-random offset.',
			[
				strength('Spread (m)', 'Maximum offset on each world axis.'),
				number('frequency', 'Seed', 1, 'Change the static scattering pattern.')
			],
			{
				default:
					'vec3 h=fract(rest*vec3(.1031,.1030,.0973)+frequency*.137); h+=dot(h,h.yzx+33.33); p+=(fract((h.xxy+h.yzz)*h.zyx)*2.-1.)*amount;'
			}
		),
		modifier(
			'noise',
			'Noise',
			'Animate a spatial gradient field or a swirling divergence-free field.',
			[
				mode(
					'mode',
					'Type',
					['Perlin', 'Curl'],
					'Perlin gives continuous displacement. Curl produces flowing swirls.'
				),
				rotation,
				strength('Amount (m)', 'World displacement multiplier for the sampled noise field.'),
				frequency,
				speed
			],
			noise.programs,
			noise.helpers
		),
		modifier('custom', 'Custom', 'Write a live GLSL modifier with typed inputs.', [
			rotation,
			custom,
			strength('Amount', 'Value supplied as amount to the GLSL body.'),
			frequency,
			speed,
			number(
				'react',
				'Live Input',
				0,
				'Automate this scalar or link it to a live value. Read it as react in GLSL.'
			)
		])
	]
);
const fields: Field[] = [cloud, camera, modifiers, preview];
const file = { kind: 'file', scope: 'scene-files' } as const;
const manifest = {
	id: 'studio.point-cloud',
	name: 'Point Cloud',
	version: '0.4.0',
	description:
		'Stream Potree 2 scans inside MapGyver. Select metadata.json, open the 3D editor and animate the points with live GLSL.',
	presentation: {
		author: 'MapGyver',
		summary: 'Navigate and animate large LiDAR scans.',
		tags: ['Potree', 'LiDAR', 'GLSL']
	},
	assets: [
		'scene.json',
		'cloud.wasm',
		'THIRD-PARTY.txt',
		'examples/ripple.glsl',
		'README.md',
		'convert.py',
		'requirements.txt'
	],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 1 },
		{ id: 'mapgyver.scene.sprites', major: 1, minMinor: 2 }
	],
	permissions: [
		{ ...gpu, required: true },
		{ ...file, required: true }
	],
	authoredTypes: [{ id: settings, schema: 3, label: 'Point Cloud', help: 'Potree 2', fields }],
	ui: [{ entry: 'guide.ts', path: 'ui/guide.js' }],
	views: [
		{ id: 'scene', label: '3D Editor', target: settings, module: 'ui/guide.js', category: '3D' }
	],
	contributes: [
		{
			id: 'cloud',
			contract: 'mapgyver.media.source',
			major: 1,
			kind: 'contribute',
			data: {
				label: 'Point Cloud',
				category: 'inputs',
				icon: 'media',
				settings,
				output: 'sprites',
				renderer: 'geometry',
				editor: 'scene'
			}
		},
		{
			id: 'geometry',
			contract: 'mapgyver.scene.sprites',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [gpu, file],
			data: { program: 'scene.json' }
		}
	]
};
const bindings: Record<string, string> = {};
function bind(fields: Field[], prefix = '') {
	for (const f of fields) {
		const path = prefix + f.id;
		if (!f.help) throw Error('Missing description for ' + path);
		if (f.definition.kind === 'folder') bind(f.definition.fields, path + '/');
		else if (f.definition.kind === 'parameter') {
			const role =
				f.id === 'metadata' ? 'file' : f.id.replace(/_([a-z])/g, (_, ch) => ch.toUpperCase());
			if (bindings[role]) throw Error('Duplicate role ' + role);
			bindings[role] = path;
		}
	}
}
bind(fields);
writeFileSync(
	new URL('./scene.json', import.meta.url),
	JSON.stringify(
		{
			module: 'cloud.wasm',
			modifierTypes,
			unitFactors,
			imports,
			capacity: 1048576,
			bindings,
			siblings: ['hierarchy.bin', 'octree.bin'],
			inputs: ['budget', 'detail', 'coloring', 'margin'],
			variants: { coloring }
		},
		null,
		2
	)
);
writeFileSync(
	new URL('./extension.ts', import.meta.url),
	"// Generated by node schema.ts\nimport {defineExtension} from '@golden/sdk';\nexport default defineExtension(" +
		JSON.stringify(manifest, null, 2) +
		');\n'
);
