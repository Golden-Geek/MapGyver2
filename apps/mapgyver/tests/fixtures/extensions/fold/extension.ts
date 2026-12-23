import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.fold:settings';

export default defineExtension({
	id: 'studio.fold',
	name: 'Paper fold',
	description: 'A folded paper sheet with two independent ink passes.',
	version: '2.0.0',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 19 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 1 }
	],
	permissions: [{ kind: 'gpu', scope: 'triangles', required: true }],
	views: [
		{ id: 'scene', label: '3D Editor', target: settings, module: 'ui/guide.js', category: '3D' }
	],
	ui: [{ entry: 'guide.ts', path: 'ui/guide.js' }],
	authoredTypes: [
		{
			id: 'studio.fold:cue',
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
			id: 'studio.fold:layer',
			label: 'Paper motion',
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
			id: 'studio.fold:clip',
			label: 'Action',
			help: '',
			schema: 1,
			fields: [
				{
					id: 'creases',
					label: 'Creases',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 16,
						fields: [
							{
								id: 'part',
								label: 'Part',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Str: 'paper' },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'component',
								label: 'Component',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Str: 'Ink' },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'initial',
								label: 'Initial',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Vec3: [0, 1, 0] },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'final',
								label: 'Final',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Vec3: [1, 0, 0] },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'amount',
								label: 'Amount',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Float: 1
									},
									constraints: {
										policy: 'Reject'
									}
								}
							},
							{
								id: 'angle_start',
								label: 'Initial angle',
								help: '',
								required: false,
								compatibleAddition: true,
								definition: {
									kind: 'parameter' as const,
									default: { Float: 0 },
									constraints: { policy: 'Reject' as const }
								}
							},
							{
								id: 'angle_end',
								label: 'Final angle',
								help: '',
								required: false,
								compatibleAddition: true,
								definition: {
									kind: 'parameter',
									default: { Float: 0 },
									constraints: { policy: 'Reject' }
								}
							},
							{
								id: 'composition',
								label: 'Composition',
								help: '',
								required: false,
								compatibleAddition: true,
								definition: {
									kind: 'parameter',
									default: { Enum: 'Override' },
									constraints: {
										policy: 'Reject',
										enum_options: [
											{ variant_id: 'replace', label: 'Replace', value: { Enum: 'Override' } },
											{ variant_id: 'offset', label: 'Offset', value: { Enum: 'Add' } }
										]
									}
								}
							}
						]
					}
				}
			]
		},
		{
			id: settings,
			schema: 3,
			label: 'Paper fold',
			help: '',
			fields: [
				{
					id: 'recolor',
					label: 'Recolor Back',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Bool: false },
						constraints: { policy: 'Reject' }
					}
				},
				{
					id: 'passes',
					label: 'Paper layers',
					required: true,
					help: '',
					definition: {
						kind: 'parameter',
						default: { Enum: 'Original' },
						constraints: {
							policy: 'Reject',
							enum_options: [
								{ variant_id: 'original', label: 'Original', value: { Enum: 'Original' } },
								{ variant_id: 'joined', label: 'Joined', value: { Enum: 'Joined' } }
							]
						}
					}
				},
				{
					id: 'spans',
					label: 'Time spans',
					required: true,
					help: '',
					definition: {
						kind: 'parameter',
						default: { Enum: 'Original' },
						constraints: {
							policy: 'Reject',
							enum_options: [
								{ variant_id: 'original', label: 'Original', value: { Enum: 'Original' } },
								{ variant_id: 'joined', label: 'Joined', value: { Enum: 'Joined' } }
							]
						}
					}
				},
				{
					id: 'view',
					label: 'Lens rig',
					help: '',
					required: true,
					definition: {
						kind: 'folder',
						canBeDisabled: false,
						fields: [
							{
								id: 'origin',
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
								id: 'aim',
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
								id: 'angle',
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
					id: 'paper',
					label: 'Paper',
					required: true,
					help: '',
					definition: {
						kind: 'folder',
						canBeDisabled: false,
						fields: [
							{
								id: 'anchor',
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
								id: 'tilt',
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
								id: 'dimensions',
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
								id: 'ink',
								label: 'Ink',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Color: [0, 1, 0, 1] },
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
				label: 'Paper fold',
				category: 'generators',
				icon: 'media',
				settings: settings,
				renderer: 'draw',
				output: 'triangles',
				editor: 'scene',
				clipLayout: {
					layers: ['passes'],
					blocks: ['spans'],
					layerModes: [
						{ value: 'Original', by: 'source' },
						{ value: 'Joined', by: 'all', label: 'All inks' }
					],
					blockModes: [
						{ value: 'Original', by: 'source' },
						{ value: 'Joined', by: 'all' }
					]
				},
				timeline: {
					cue: 'studio.fold:cue',
					layer: 'studio.fold:layer',
					clip: 'studio.fold:clip',
					tracks: 'creases'
				},
				geometry: {
					animation: {
						target: ['part'],
						property: ['component'],
						from: ['initial'],
						to: ['final'],
						blend: ['composition'],
						outputs: [
							{ target: 'paper', property: 'Ink', path: ['paper', 'ink'], mode: 'linear' },
							{ target: 'paper', property: 'Slide', path: ['paper', 'anchor'], mode: 'linear' },
							{ target: 'paper', property: 'Turn', path: ['paper', 'tilt'], mode: 'rotation' },
							{
								target: 'paper',
								property: 'Lens',
								path: ['view', 'angle'],
								mode: 'linear',
								endpoints: [['angle_start'], ['angle_end']]
							}
						]
					},
					spatial: {
						objects: [
							{
								path: ['paper'],
								position: ['anchor'],
								rotation: ['tilt'],
								scale: ['dimensions']
							}
						],
						camera: {
							path: ['view'],
							eye: ['origin'],
							target: ['aim'],
							fov: ['angle']
						}
					},
					views: [
						{ id: 'front', label: 'Front', enabled: true },
						{ id: 'reverse', label: 'Back', enabled: true, resolveWhen: ['recolor'] }
					],
					uniforms: [
						['view', 'origin'],
						['view', 'aim'],
						['view', 'angle'],
						['paper', 'ink'],
						['paper', 'anchor'],
						['paper', 'tilt'],
						['paper', 'dimensions']
					],
					fields: [],
					instancesPerRow: 1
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
