import { defineExtension, schema } from '@golden/sdk';

const guideNumber = schema.number(-1e12, 1e12);
const lane = schema.list(guideNumber, 4, 4);
const guideVector = schema.list(guideNumber, 3, 3);
const guideInputs = schema.record([
	schema.field('uniforms', schema.list(lane, 3)),
	schema.field('rows', schema.list(schema.list(lane, 5), 128, 0))
]);
const guides = schema.record([
	schema.field('eye', guideVector),
	schema.field('target', guideVector),
	schema.field('roll', guideNumber),
	schema.field('fov', schema.number(1, 179)),
	schema.field(
		'items',
		schema.list(
			schema.record([
				schema.field('form', schema.enum(['box', 'sphere', 'anchor', 'skip'])),
				schema.field('center', guideVector),
				schema.field('rotation', guideVector),
				schema.field('size', guideVector)
			]),
			128,
			0
		)
	)
]);

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.enamel:settings';

const owner = 'studio.enamel';
const key = 'studio.enamel.framing@1';
const scope = 'framing';
const budget = { maxInputBytes: 65536, maxOutputBytes: 65536, timeoutMs: 200 };
const fov = schema.number(1, 179);
const result = schema.record([schema.field('fov', fov)]);
const frames = schema.list(schema.integer(0, 0), 1, 1);
const references = schema.list(
	schema.record([
		schema.field('caption', schema.string(131072)),
		schema.field('at', schema.number(0, 86400), false)
	]),
	8,
	1
);
const numbers = schema.list(schema.number(-1000000, 1000000), 4, 1);
const objectRow = schema.record([
	schema.field('name', schema.string(1024)),
	schema.field('enabled', schema.boolean(), false),
	schema.field('context', schema.record([schema.field('turn', numbers)]), false),

	schema.field(
		'values',
		schema.record([
			schema.field('location', numbers, false),
			schema.field('size', numbers, false),
			schema.field('z', numbers, false),
			schema.field('paint', numbers, false)
		])
	)
]);
const currentScene = schema.record([
	schema.field('rows', schema.list(objectRow, 128, 0)),
	schema.field('added', schema.list(schema.string(1024), 128, 0)),
	schema.field('disabled', schema.list(schema.string(1024), 128, 0)),
	schema.field('removed', schema.list(schema.string(1024), 128, 0))
]);
const input = schema.record([
	schema.field('currentScene', currentScene, false),
	schema.field('references', references, false),
	schema.field(
		'frameSize',
		schema.record([
			schema.field('width', schema.integer(1, 16384)),
			schema.field('height', schema.integer(1, 16384))
		])
	),
	schema.field('share_sample', schema.boolean()),
	schema.field('previous', result, false),
	schema.field('reviewFrames', frames, false),
	schema.field('lens', schema.number(1, 179)),
	schema.field('duration', schema.number(0, 86400)),
	schema.field('fps', schema.number(1, 1000)),
	schema.field(
		'cues',
		schema.list(
			schema.record([
				schema.field('at', schema.number(0, 86400)),
				schema.field('instruction', schema.string(128))
			]),
			16
		)
	)
]);
const lens = schema.record([
	schema.field('parameter', schema.record([schema.field('Float', fov)]))
]);
const camera = schema.record([schema.field('folder', schema.record([schema.field('lens', lens)]))]);
const output = schema.record([
	schema.field('summary', schema.string(64)),
	schema.field('proposal', result),
	schema.field('reviewFrames', frames),
	schema.field('allowImageReview', schema.boolean()),
	schema.field('repairLimit', schema.integer(0, 1)),
	schema.field('warnings', schema.list(schema.string(128), 4)),
	schema.field('issues', schema.list(schema.string(128), 4)),
	schema.field('settings', schema.record([schema.field('camera', camera)]))
]);
const focusKey = 'studio.enamel.focus@1';
const focusFields = ['location', 'size', 'z', 'paint'];
const focusNames = ['location', 'size', 'z', 'paint'];
const focusInput = schema.record([
	schema.field('references', references, false),
	schema.field('prompt', schema.string(8192)),
	schema.field('rows', schema.list(objectRow, 256, 1))
]);
const updates = schema.record([
	schema.field(
		'changes',
		schema.list(
			schema.record([
				schema.field('slot', schema.integer(0, 255)),
				schema.field('field', schema.enum(focusNames)),
				schema.field('value', numbers)
			]),
			512
		)
	)
]);
const focusBudget = { maxInputBytes: 196608, maxOutputBytes: 196608, timeoutMs: 400 };
export default defineExtension({
	id: 'studio.enamel',
	name: 'Enamel tiles',
	description: 'Overlapping tiles with a separate depth channel.',
	version: '2.8.0',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 17 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 0 }
	],
	permissions: [
		{ kind: 'gpu', scope: 'triangles', required: true },
		{ kind: 'service', scope, required: true },
		{ kind: 'aiGeneration', scope, required: false }
	],
	usesServices: [
		{ owner, key: focusKey, methods: ['prepare', 'finish', 'compose-generation'] },
		{
			owner,
			key,
			methods: ['prepare', 'finish', 'compose-generation', 'sample-generation', 'frame-guides']
		}
	],
	publishesServices: [
		{
			owner,
			key: focusKey,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'prepare',
					handler: 'focus-prepare',
					scope,
					budget: focusBudget,
					input: schema.document(focusInput),
					output: schema.document(
						schema.record([
							schema.field('instructions', schema.string(2048)),
							schema.field('input', schema.string(131072)),
							schema.field('imageCount', schema.integer(0, 8))
						])
					)
				},
				{
					id: 'finish',
					handler: 'focus-finish',
					scope,
					budget: focusBudget,
					input: schema.document(updates),
					output: schema.document(updates)
				},
				{
					id: 'compose-generation',
					handler: 'focus-compose',
					scope,
					budget: focusBudget,
					input: schema.document(
						schema.record([schema.field('request', focusInput), schema.field('result', updates)])
					),
					output: schema.document(updates)
				}
			]
		},
		{
			owner,
			key,
			minor: 1,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'prepare',
					handler: 'prepare',
					scope,
					budget: focusBudget,
					input: schema.document(input),
					output: schema.document(
						schema.record([
							schema.field('instructions', schema.string(128)),
							schema.field('input', schema.string(131072)),
							schema.field('imageCount', schema.integer(0, 8))
						])
					)
				},
				{
					id: 'finish',
					handler: 'finish',
					scope,
					budget,
					input: schema.document(result),
					output: schema.document(result)
				},
				{
					id: 'compose-generation',
					handler: 'compose-generation',
					scope,
					budget: focusBudget,
					input: schema.document(
						schema.record([schema.field('request', input), schema.field('result', result)])
					),
					output: schema.document(output)
				},
				{
					id: 'frame-guides',
					handler: 'frame-guides',
					scope,
					budget: { maxInputBytes: 196608, maxOutputBytes: 196608, timeoutMs: 400 },
					input: schema.document(guideInputs),
					output: schema.document(guides)
				},
				{
					id: 'sample-generation',
					handler: 'sample-generation',
					scope,
					budget,
					input: schema.document(
						schema.record([
							schema.field('request', input),
							schema.field('proposal', result),
							schema.field('frame', schema.integer(0, 0))
						])
					),
					output: schema.document(
						schema.record([
							schema.field('settings', schema.record([schema.field('camera', camera)]))
						])
					)
				}
			]
		}
	],
	activate(ctx) {
		ctx.services.bind('focus-prepare', (request) => ({
			instructions:
				'Edit only selected tiles. Return changes indexed by zero-based row slot. Each value is an array matching its original length. Use linear RGBA for paint.',
			input: JSON.stringify(request),
			imageCount: request.references?.length ?? 0
		}));
		ctx.services.bind('frame-guides', ({ uniforms, rows }) => ({
			eye: uniforms[0].slice(0, 3),
			target: uniforms[1].slice(0, 3),
			fov: uniforms[2][0],
			roll: 0,
			items: rows.map((row) => ({
				form: 'anchor' as const,
				center: row[2].slice(0, 3),
				rotation: row[3].slice(0, 3),
				size: row[4].slice(0, 3)
			}))
		}));
		ctx.services.bind('focus-finish', (value) => value);
		ctx.services.bind('focus-compose', ({ result }) => result);
		ctx.services.bind('prepare', ({ share_sample, ...request }) => ({
			imageCount: request.previous
				? share_sample && request.reviewFrames
					? 1
					: 0
				: (request.references?.length ?? 0),
			instructions:
				'Recommend a vertical field of view in degrees. Use attached references in order as framing examples.',
			input: JSON.stringify(request)
		}));
		ctx.services.bind('finish', (value) => value);
		ctx.services.bind('sample-generation', ({ proposal: { fov } }) => ({
			settings: { camera: { folder: { lens: { parameter: { Float: fov } } } } }
		}));
		ctx.services.bind('compose-generation', ({ request, result: { fov } }) => ({
			allowImageReview: request.share_sample,
			repairLimit: 1,
			proposal: { fov },
			reviewFrames: [0],
			summary: 'Set field of view to ' + fov + ' degrees.',
			warnings: fov < 15 ? ['Lens is too narrow. Use at least 15 degrees.'] : [],
			issues: [],
			settings: { camera: { folder: { lens: { parameter: { Float: fov } } } } }
		}));
	},
	views: [
		{ id: 'scene', label: '3D Editor', target: settings, module: 'ui/guide.js', category: '3D' }
	],
	ui: [{ entry: 'guide.ts', path: 'ui/guide.js' }],
	authoredTypes: [
		{
			id: 'studio.enamel:cue',
			label: 'Direction',
			help: '',
			schema: 1,
			fields: [
				{
					id: 'instruction',
					label: 'Instruction',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: {
							Str: ''
						},
						constraints: {
							policy: 'Reject'
						}
					}
				}
			]
		},
		{
			id: 'studio.enamel:layer',
			label: 'Tile motion',
			help: '',
			schema: 1,
			fields: [
				{
					id: 'group',
					label: 'Group',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: {
							Int: 1
						},
						constraints: {
							policy: 'Reject'
						}
					}
				}
			]
		},
		{
			id: 'studio.enamel:clip',
			label: 'Action',
			help: '',
			schema: 1,
			fields: [
				{
					id: 'coats',
					label: 'Coats',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 16,
						fields: [
							{
								id: 'amount',
								label: 'Amount',
								help: '',
								required: true,
								definition: {
									kind: 'curve',
									enabled: true,
									canBeDisabled: false
								}
							}
						]
					}
				}
			]
		},
		{
			id: settings,
			schema: 6,
			label: 'Enamel tiles',
			help: '',
			fields: [
				{
					id: 'camera',
					label: 'Output camera',
					help: '',
					required: true,
					definition: {
						kind: 'folder',
						canBeDisabled: false,
						fields: [
							{
								id: 'eye',
								label: 'Eye',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Vec3: [0, 0, -4]
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'look',
								label: 'Target',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Vec3: [0, 0, 0]
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'share_sample',
								label: 'Share lens preview',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Bool: false },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'lens',
								label: 'Field of view',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Float: 46
									},
									constraints: {
										policy: 'Reject'
									}
								}
							}
						]
					}
				},
				{
					id: 'baseline',
					label: 'Generation baseline',
					help: 'IDs from the last applied generation. Used to compare additions and removals.',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 0,
						initialRows: 0,
						maxRows: 128,
						fields: [
							{
								id: 'identity',
								label: 'Original ID',
								required: true,
								help: 'Object name at generation time.',
								definition: {
									kind: 'parameter',
									default: { Str: 'tile' },
									constraints: { policy: 'Reject' }
								}
							}
						]
					}
				},
				{
					id: 'tiles',
					label: 'Tiles',
					required: true,
					help: '',
					definition: {
						kind: 'collection',
						minRows: 0,
						initialRows: 1,
						folderDepth: 2,
						rowCanBeDisabled: true,
						maxRows: 768,
						fields: [
							{
								id: 'location',
								label: 'Position',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Vec3: [0, 0, 0]
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'turn',
								label: 'Rotation',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Vec3: [0, 0, 0]
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'size',
								label: 'Size',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Vec3: [2, 2, 1]
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'z',
								label: 'Depth',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Float: 0.25 },
									constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } }
								}
							},
							{
								id: 'paint',
								label: 'Paint',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Color: [1, 0, 0, 1] },
									constraints: { policy: 'Reject' }
								}
							}
						]
					}
				}
			]
		}
	],
	contributes: [
		{
			id: 'source',
			contract: 'mapgyver.media.source',
			major: 1,
			kind: 'contribute',
			data: {
				label: 'Enamel tiles',
				category: 'generators',
				icon: 'media',
				settings: settings,
				renderer: 'draw',
				output: 'triangles',
				editor: 'scene',
				generation: {
					referenceImages: true,
					frameGuides: true,
					cueTitles: true,
					focus: {
						service: focusKey,
						baseline: { collection: ['baseline'], key: 'identity' },
						collection: ['tiles'],
						fields: focusFields,
						context: ['turn']
					},
					service: key,
					frameSize: true,
					settings: [
						['camera', 'lens'],
						['camera', 'share_sample']
					],
					cueFields: [['instruction']]
				},
				timeline: {
					cue: 'studio.enamel:cue',
					layer: 'studio.enamel:layer',
					clip: 'studio.enamel:clip',
					tracks: 'coats'
				},
				geometry: {
					drawEmpty: true,
					spatial: {
						items: {
							minimum: 0,
							presets: [
								{
									id: 'tile',
									label: 'Tile',
									folders: ['Design', 'Inlays'],
									values: [{ field: 'z', value: { Float: 0.65 } }]
								}
							]
						},
						objects: [
							{
								path: ['tiles'],
								position: ['location'],
								rotation: ['turn'],
								scale: ['size']
							}
						],
						camera: {
							path: ['camera'],
							eye: ['eye'],
							target: ['look'],
							fov: ['lens']
						}
					},
					views: [
						{ id: 'beauty', label: 'Color', enabled: true },
						{ id: 'distance', label: 'Depth', enabled: false }
					],
					uniforms: [
						['camera', 'eye'],
						['camera', 'look'],
						['camera', 'lens']
					],
					collection: ['tiles'],
					fields: [['z'], ['paint'], ['location'], ['turn'], ['size']],
					instancesPerRow: 2
				}
			}
		},
		{
			id: 'draw',
			contract: 'golden.video.triangles',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [gpu],
			data: { program: 'draw.json' }
		}
	]
});
