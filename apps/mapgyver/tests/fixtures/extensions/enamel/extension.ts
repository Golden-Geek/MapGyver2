import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.enamel:settings';

export default defineExtension({
	id: 'studio.enamel',
	name: 'Enamel tiles',
	description: 'Overlapping tiles with a separate depth channel.',
	version: '2.0.0',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 4 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 0 }
	],
	permissions: [{ kind: 'gpu', scope: 'triangles', required: true }],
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
