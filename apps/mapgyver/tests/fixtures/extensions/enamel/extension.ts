import { defineExtension, schema } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.enamel:settings';

const owner = 'studio.enamel';
const key = 'studio.enamel.framing@1';
const scope = 'framing';
const budget = { maxInputBytes: 8192, maxOutputBytes: 8192, timeoutMs: 200 };
const fov = schema.number(1, 179);
const result = schema.record([schema.field('fov', fov)]);
const frames = schema.list(schema.integer(0, 0), 1, 1);
const input = schema.record([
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
export default defineExtension({
	id: 'studio.enamel',
	name: 'Enamel tiles',
	description: 'Overlapping tiles with a separate depth channel.',
	version: '2.0.0',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 10 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 0 }
	],
	permissions: [
		{ kind: 'gpu', scope: 'triangles', required: true },
		{ kind: 'service', scope, required: true },
		{ kind: 'aiGeneration', scope, required: false }
	],
	usesServices: [
		{ owner, key, methods: ['prepare', 'finish', 'compose-generation', 'sample-generation'] }
	],
	publishesServices: [
		{
			owner,
			key,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'prepare',
					handler: 'prepare',
					scope,
					budget,
					input: schema.document(input),
					output: schema.document(
						schema.record([
							schema.field('instructions', schema.string(128)),
							schema.field('input', schema.string(4096)),
							schema.field('imageCount', schema.integer(0, 1))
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
					budget,
					input: schema.document(
						schema.record([schema.field('request', input), schema.field('result', result)])
					),
					output: schema.document(output)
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
		ctx.services.bind('prepare', ({ share_sample, ...request }) => ({
			imageCount: share_sample && request.previous && request.reviewFrames ? 1 : 0,
			instructions: 'Recommend a vertical field of view in degrees.',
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
			schema: 2,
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
					id: 'tiles',
					label: 'Tiles',
					required: true,
					help: '',
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 32,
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
					spatial: {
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
