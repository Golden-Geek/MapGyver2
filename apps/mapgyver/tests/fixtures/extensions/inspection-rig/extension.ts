import { defineExtension, schema } from '@golden/sdk';
import { capture, compose, inspect } from './generation';

const settingsType = 'lab.rig:inspection-settings';

const copyKey = {
	id: 'copy-key',
	label: 'Member key',
	help: '',
	required: true,
	definition: {
		kind: 'parameter' as const,
		constraints: { policy: 'ClampAdapt' as const },
		default: { Str: '' }
	}
};

const mountReference = {
	kind: 'parameter' as const,
	constraints: { policy: 'ClampAdapt' as const },
	default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } }
};

const registration = {
	id: 'registration',
	label: 'Registration',
	help: '',
	required: true,
	definition: mountReference
};

const profiles = {
	id: 'profiles',
	label: 'Profiles',
	help: '',
	required: true,
	definition: {
		kind: 'collection' as const,
		minRows: 0,
		maxRows: 64,
		fields: [
			{
				id: 'dimensions',
				label: 'Dimensions',
				help: '',
				required: true,
				definition: {
					kind: 'parameter' as const,
					constraints: { policy: 'ClampAdapt' as const },
					default: { Vec3: [1, 1, 0.1] as [number, number, number] }
				}
			}
		]
	}
};

const covers = {
	id: 'covers',
	label: 'Covers',
	help: '',
	required: true,
	definition: {
		kind: 'collection' as const,
		minRows: 0,
		maxRows: 64,
		rowCanBeDisabled: true,
		fields: [
			{ id: 'part', label: 'Part', help: '', required: true, definition: mountReference },
			{ id: 'profile', label: 'Profile', help: '', required: true, definition: mountReference },
			{
				id: 'visible',
				label: 'Visible',
				help: '',
				required: true,
				definition: {
					kind: 'parameter' as const,
					constraints: { policy: 'ClampAdapt' as const },
					default: { Bool: true }
				}
			},
			{
				id: 'offset',
				label: 'Offset',
				help: '',
				required: true,
				definition: {
					kind: 'parameter' as const,
					constraints: { policy: 'ClampAdapt' as const },
					default: { Vec3: [0, 0, 0] as [number, number, number] }
				}
			}
		]
	}
};

const registers = {
	id: 'registers',
	label: 'Registers',
	help: '',
	required: true,
	definition: {
		kind: 'collection' as const,
		maxRows: 16,
		minRows: 0,
		rowCanBeDisabled: false,
		fields: [
			copyKey,
			{ id: 'base', label: 'Base', help: '', required: true, definition: mountReference },
			{
				id: 'links',
				label: 'Links',
				help: '',
				required: true,
				definition: {
					kind: 'collection' as const,
					maxRows: 16,
					minRows: 0,
					rowCanBeDisabled: false,
					fields: [
						copyKey,
						{ id: 'object', label: 'Object', help: '', required: true, definition: mountReference }
					]
				}
			},
			{
				id: 'skips',
				label: 'Skipped keys',
				help: '',
				required: true,
				definition: {
					kind: 'collection' as const,
					maxRows: 2,
					minRows: 0,
					rowCanBeDisabled: false,
					fields: [copyKey]
				}
			}
		]
	}
};

const localId = schema.string(64);

const nanoseconds = schema.string(32);

const address = schema.record([
	schema.field('handle', localId),
	schema.field('fields', schema.list(localId, 16))
]);

const changes = schema.list(
	schema.taggedUnion('kind', [
		schema.variant('create', [
			schema.field('handle', localId),
			schema.field('parent', address),
			schema.field('branch', schema.enum(['row', 'folder'])),
			schema.field('label', schema.string(128))
		]),
		schema.variant('set', [
			schema.field('at', address),
			schema.field(
				'value',
				schema.taggedUnion('kind', [
					schema.variant('bool', [schema.field('value', schema.boolean())]),
					schema.variant('int', [schema.field('value', schema.integer(-2147483648, 2147483647))]),
					schema.variant('float', [schema.field('value', schema.number())]),
					schema.variant('str', [schema.field('value', schema.string(8192))]),
					schema.variant('enum', [schema.field('value', schema.string(256))]),
					schema.variant('vec2', [schema.field('value', schema.list(schema.number(), 2, 2))]),
					schema.variant('vec3', [schema.field('value', schema.list(schema.number(), 3, 3))]),
					schema.variant('color', [schema.field('value', schema.list(schema.number(), 4, 4))])
				])
			)
		]),
		schema.variant('reference', [
			schema.field('at', address),
			schema.field('target', address, false)
		]),
		schema.variant('move', [
			schema.field('handle', localId),
			schema.field('parent', address),
			schema.field('after', localId, false)
		]),
		schema.variant('enable', [
			schema.field('at', address),
			schema.field('enabled', schema.boolean())
		]),
		schema.variant('delete', [schema.field('handle', localId)]),
		schema.variant('rename', [
			schema.field('handle', localId),
			schema.field('label', schema.string(128))
		])
	]),
	4096
);

const report = schema.record([
	schema.field('code', localId),
	schema.field('severity', schema.enum(['info', 'warning', 'error'])),
	schema.field('subjects', schema.list(localId, 16, 1), false),
	schema.field(
		'time',
		schema.record([
			schema.field('startNs', schema.string(20)),
			schema.field('lengthNs', schema.string(20))
		]),
		false
	),
	schema.field('expected', schema.string(512)),
	schema.field('actual', schema.string(512)),
	schema.field('remedy', schema.string(512), false),
	schema.field('constraint', schema.boolean(), false)
]);

const reviewDetails = schema.record([
	schema.field(
		'replacements',
		schema.list(
			schema.record([schema.field('removed', localId), schema.field('added', localId)]),
			256,
			1
		),
		false
	),
	schema.field(
		'overrides',
		schema.list(
			schema.record([
				schema.field(
					'at',
					schema.record([
						schema.field('handle', localId),
						schema.field('fields', schema.list(localId, 16, 1))
					])
				),
				schema.field('decision', schema.enum(['keep-local', 'accept-generated', 'detach']))
			]),
			256,
			1
		),
		false
	),
	schema.field('diagnostics', schema.list(report, 256, 1), false)
]);

const capturedItem = schema.record([
	schema.field('handle', localId),
	schema.field('label', schema.string(1024)),
	schema.field('enabled', schema.boolean()),
	schema.field('branch', schema.enum(['root', 'row', 'folder'])),
	schema.field('parent', address, false),
	schema.field('root', schema.enum(['settings', 'cue', 'layer', 'clip']), false),
	schema.field('schema', schema.string(192), false),
	schema.field('ownerLabel', schema.string(1024), false),
	schema.field('timeNs', nanoseconds, false),
	schema.field('startNs', nanoseconds, false),
	schema.field('lengthNs', nanoseconds, false)
]);

const capturedFields = schema.field(
	'fields',
	schema.list(
		schema.record([
			schema.field('at', address),
			schema.field('label', schema.string(1024)),
			schema.field(
				'value',
				schema.taggedUnion('kind', [
					schema.variant('bool', [schema.field('value', schema.boolean())]),
					schema.variant('int', [schema.field('value', schema.integer(-2147483648, 2147483647))]),
					schema.variant('float', [schema.field('value', schema.number())]),
					schema.variant('str', [schema.field('value', schema.string(65536))]),
					schema.variant('enum', [schema.field('value', localId)]),
					schema.variant('vec2', [schema.field('value', schema.list(schema.number(), 2, 2))]),
					schema.variant('vec3', [schema.field('value', schema.list(schema.number(), 3, 3))]),
					schema.variant('color', [schema.field('value', schema.list(schema.number(), 4, 4))]),
					schema.variant('reference', [
						schema.field('target', address, false),
						schema.field('unavailable', schema.boolean(), false)
					])
				])
			),
			schema.field('readOnly', schema.boolean())
		]),
		4096
	)
);
const capturedExtent = schema.field(
	'extent',
	schema.record([schema.field('width', schema.number()), schema.field('height', schema.number())])
);
const capturedView = schema.field('reviewView', localId, false);
const capturedTimeline = schema.field(
	'timeline',
	schema.record([
		schema.field('fps', schema.number()),
		schema.field('durationNs', nanoseconds),
		schema.field('atNs', nanoseconds)
	]),
	false
);
const capturedMedia = schema.record([
	schema.field('items', schema.list(capturedItem, 4096)),
	capturedFields,
	schema.field('selected', schema.list(localId, 4096)),
	schema.field(
		'operations',
		schema.list(
			schema.enum(['create', 'set', 'reference', 'move', 'enable', 'delete', 'rename']),
			7,
			1
		)
	),
	capturedExtent,
	capturedView,
	capturedTimeline
]);

const inspectionContext = schema.record([
	schema.field('limitDegrees', schema.number()),
	schema.field('panel', localId),
	schema.field('midpointNs', schema.string(20))
]);
const repairInput = schema.record([
	schema.field('changes', changes),
	schema.field(
		'diagnostics',
		schema.list(
			schema.record([
				schema.field('code', localId),
				schema.field('severity', schema.enum(['info', 'warning', 'error'])),
				schema.field('constraint', schema.boolean()),
				schema.field('source', schema.string(256)),
				schema.field('subjects', schema.list(localId, 16)),
				schema.field(
					'time',
					schema.record([
						schema.field('startNs', schema.string(20)),
						schema.field('lengthNs', schema.string(20))
					]),
					false
				),
				schema.field('expected', schema.string(2048)),
				schema.field('actual', schema.string(2048)),
				schema.field('remedy', schema.string(2048), false)
			]),
			64,
			1
		)
	),
	schema.field('omittedDiagnostics', schema.integer(0, 4294967295)),
	schema.field('inspectionContext', inspectionContext, false)
]);

const localRequest = schema.record([
	schema.field('hinge', schema.string(256)),
	schema.field('motion', schema.string(256)),
	schema.field('summary', schema.string(8192)),
	schema.field('route', schema.string(256)),
	schema.field('sensor', localId),
	schema.field('panel', localId),
	schema.field('midpointNs', schema.string(20)),
	schema.field('measureRoute', localId),
	schema.field('leverMetres', schema.number(0, 1000)),
	schema.field('limitMetres', schema.number(0, 1000))
]);

const answer = schema.record([schema.field('degrees', schema.integer(0, 170))]);
const sampleTime = schema.string(20);
const vec3 = schema.list(schema.number(), 3, 3);
const observation = schema.record([
	schema.field('atNs', sampleTime),
	schema.field(
		'selection',
		schema.list(
			schema.record([
				schema.field('handle', localId),
				schema.field('active', schema.boolean()),
				schema.field('origin', vec3),
				schema.field('pin', vec3),
				schema.field('rotation', schema.list(schema.number(), 4, 4)),
				schema.field('scale', schema.number()),
				schema.field('localAngles', vec3, false),
				schema.field(
					'bounds',
					schema.record([schema.field('min', vec3), schema.field('max', vec3)]),
					false
				)
			]),
			64
		)
	),
	schema.field(
		'camera',
		schema.record([
			schema.field('eye', vec3),
			schema.field('target', vec3),
			schema.field('roll', schema.number()),
			schema.field('fov', schema.number(), false),
			schema.field('focus', schema.number(), false)
		]),
		false
	)
]);
const stagedObservations = schema.record([
	schema.field(
		'snapshot',
		schema.record([
			schema.field(
				'items',
				schema.list(
					schema.record([
						schema.field('handle', localId),
						schema.field('label', schema.string(1024)),
						schema.field('enabled', schema.boolean()),
						schema.field('branch', schema.enum(['root', 'row', 'folder'])),
						schema.field('parent', address, false),
						schema.field('root', schema.enum(['settings', 'cue', 'layer', 'clip']), false),
						schema.field('schema', schema.string(192), false),
						schema.field('ownerLabel', schema.string(1024), false),
						schema.field('timeNs', nanoseconds, false),
						schema.field('startNs', nanoseconds, false),
						schema.field('lengthNs', nanoseconds, false),
						schema.field('effectiveEnabled', schema.boolean()),
						schema.field('layerLabel', schema.string(1024), false)
					]),
					4096
				)
			),
			capturedFields
		])
	),
	capturedExtent,
	capturedView,
	capturedTimeline,
	schema.field('poseSamples', schema.list(observation, 256, 1), false)
]);
const inspectionRequest = schema.record([
	schema.field('context', inspectionContext),
	schema.field(
		'sampling',
		schema.record([
			schema.field('subjects', schema.list(localId, 64)),
			schema.field('timesNs', schema.list(sampleTime, 256, 1))
		]),
		false
	)
]);
const frame = schema.integer(0, 9007199254740991);
const appendedClip = schema.record([
	schema.field('handle', localId),
	schema.field('label', schema.string(128)),
	schema.field('startFrame', frame),
	schema.field('endFrame', frame)
]);
const timelineAppend = schema.list(
	schema.record([
		schema.field('handle', localId),
		schema.field('label', schema.string(128)),
		schema.field('clips', schema.list(appendedClip, 192, 1))
	]),
	16,
	1
);

export default defineExtension({
	authoredTypes: [
		{
			fields: [
				{
					definition: {
						canBeDisabled: false,
						fields: [
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'eye',
								label: 'eye',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'target',
								label: 'target',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'angle',
								label: 'angle',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'speed',
								label: 'speed',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Bool: true
									},
									kind: 'parameter'
								},
								help: '',
								id: 'resolve',
								label: 'resolve',
								required: true
							},
							{
								id: 'focus-distance',
								label: 'Focus distance',
								help: 'Physical distance to the probe focus plane.',
								required: false,
								compatibleAddition: true,
								definition: {
									kind: 'parameter',
									default: { Float: 5 },
									constraints: {
										policy: 'Reject',
										range: { kind: 'uniform', min: 0.01, max: 1000 }
									}
								}
							}
						],
						kind: 'folder'
					},
					help: '',
					id: 'lens',
					label: 'lens',
					required: true
				},
				{
					definition: {
						canBeDisabled: false,
						fields: [
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'speed',
								label: 'speed',
								required: true
							},
							{
								id: 'clearance',
								label: 'Sensor travel limit',
								help: 'Maximum sensor movement for a proposed hinge angle, in local metres.',
								required: true,
								definition: {
									kind: 'parameter',
									default: {
										Float: 4
									},
									constraints: {
										policy: 'ClampAdapt'
									}
								}
							}
						],
						kind: 'folder'
					},
					help: '',
					id: 'motor',
					label: 'motor',
					required: true
				},
				{
					definition: {
						fields: [
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Reference: {
											uuid: '00000000-0000-0000-0000-000000000000'
										}
									},
									kind: 'parameter'
								},
								help: '',
								id: 'parent',
								label: 'parent',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'pivot',
								label: 'pivot',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'position',
								label: 'position',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'rotation',
								label: 'rotation',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'scale',
								label: 'scale',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'center',
								label: 'center',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'dimensions',
								label: 'dimensions',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Bool: false
									},
									kind: 'parameter'
								},
								help: '',
								id: 'visible',
								label: 'visible',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Str: 'Bearing'
									},
									kind: 'parameter'
								},
								help: '',
								id: 'label',
								label: 'label',
								required: true
							},
							{
								definition: {
									canBeDisabled: false,
									fields: [
										{
											definition: {
												constraints: {
													policy: 'ClampAdapt'
												},
												default: {
													Reference: {
														uuid: '00000000-0000-0000-0000-000000000000'
													}
												},
												kind: 'parameter'
											},
											help: '',
											id: 'link',
											label: 'link',
											required: true
										}
									],
									kind: 'folder'
								},
								help: '',
								id: 'socket',
								label: 'socket',
								required: true
							},
							copyKey,
							registration
						],
						folderDepth: 2,
						kind: 'collection',
						maxRows: 64,
						minRows: 0,
						rowCanBeDisabled: true
					},
					help: '',
					id: 'parts',
					label: 'parts',
					required: true
				},
				{
					id: 'mounts',
					label: 'Mounts',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						fields: [
							{
								id: 'attached-to',
								label: 'Attached to',
								help: '',
								required: true,
								definition: mountReference
							},
							{
								id: 'signal',
								label: 'Signal',
								help: '',
								required: true,
								definition: mountReference
							},
							copyKey
						],
						folderDepth: 2,
						maxRows: 12,
						minRows: 0,
						rowCanBeDisabled: true
					}
				},
				registers,
				profiles,
				covers,
				{
					definition: {
						constraints: {
							policy: 'ClampAdapt'
						},
						default: {
							Reference: {
								uuid: '00000000-0000-0000-0000-000000000000'
							}
						},
						kind: 'parameter'
					},
					help: '',
					id: 'bookmark',
					label: 'bookmark',
					required: true
				},
				{
					definition: {
						constraints: {
							policy: 'ClampAdapt'
						},
						default: {
							Reference: {
								uuid: '00000000-0000-0000-0000-000000000000'
							}
						},
						kind: 'parameter'
					},
					help: '',
					id: 'eye-parent',
					label: 'eye-parent',
					required: true
				},
				{
					definition: {
						constraints: {
							policy: 'ClampAdapt'
						},
						default: {
							Reference: {
								uuid: '00000000-0000-0000-0000-000000000000'
							}
						},
						kind: 'parameter'
					},
					help: '',
					id: 'target-parent',
					label: 'target-parent',
					required: true
				},
				{
					definition: {
						constraints: {
							policy: 'ClampAdapt'
						},
						default: {
							Bool: false
						},
						kind: 'parameter'
					},
					help: '',
					id: 'target-bounds',
					label: 'target-bounds',
					required: true
				}
			],
			help: '',
			id: settingsType,
			label: 'settings',
			schema: 1
		},
		{
			fields: [
				{
					definition: {
						canBeDisabled: false,
						fields: [
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'speed',
								label: 'speed',
								required: true
							}
						],
						kind: 'folder'
					},
					help: '',
					id: 'focus',
					label: 'focus',
					required: true
				},
				{
					definition: {
						canBeDisabled: false,
						fields: [
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'speed',
								label: 'speed',
								required: true
							}
						],
						kind: 'folder'
					},
					help: '',
					id: 'travel',
					label: 'travel',
					required: true
				}
			],
			help: '',
			id: 'lab.rig:cue',
			label: 'cue',
			schema: 1
		},
		{
			fields: [
				{
					definition: {
						constraints: {
							policy: 'ClampAdapt'
						},
						default: {
							Float: 1
						},
						kind: 'parameter'
					},
					help: '',
					id: 'gain',
					label: 'gain',
					required: true
				}
			],
			help: '',
			id: 'lab.rig:layer',
			label: 'layer',
			schema: 1
		},
		{
			fields: [
				{
					definition: {
						fields: [
							{
								definition: {
									constraints: {
										enum_options: [
											{
												label: 'row',
												value: {
													Enum: 'row'
												},
												variant_id: 'row'
											},
											{
												label: 'camera',
												value: {
													Enum: 'camera'
												},
												variant_id: 'camera'
											},
											{
												label: 'global',
												value: {
													Enum: 'global'
												},
												variant_id: 'global'
											}
										],
										policy: 'ClampAdapt'
									},
									default: {
										Enum: 'row'
									},
									kind: 'parameter'
								},
								help: '',
								id: 'role',
								label: 'role',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Reference: {
											uuid: '00000000-0000-0000-0000-000000000000'
										}
									},
									kind: 'parameter'
								},
								help: '',
								id: 'target',
								label: 'target',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Str: 'turn'
									},
									kind: 'parameter'
								},
								help: '',
								id: 'property',
								label: 'property',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'start',
								label: 'start',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Vec3: [0, 0, 0]
									},
									kind: 'parameter'
								},
								help: '',
								id: 'end',
								label: 'end',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'low',
								label: 'low',
								required: true
							},
							{
								definition: {
									constraints: {
										policy: 'ClampAdapt'
									},
									default: {
										Float: 1
									},
									kind: 'parameter'
								},
								help: '',
								id: 'high',
								label: 'high',
								required: true
							},
							{
								definition: {
									canBeDisabled: false,
									enabled: true,
									kind: 'curve'
								},
								help: '',
								id: 'curve',
								label: 'curve',
								required: true
							},
							copyKey
						],
						folderDepth: 2,
						kind: 'collection',
						maxRows: 64,
						minRows: 0,
						rowCanBeDisabled: true
					},
					help: '',
					id: 'tracks',
					label: 'tracks',
					required: true
				}
			],
			help: '',
			id: 'lab.rig:clip',
			label: 'clip',
			schema: 1
		}
	],
	contributes: [
		{
			contract: 'mapgyver.media.source',
			data: {
				category: 'generators',
				geometry: {
					camera: {
						eye: ['lens', 'eye'],
						fov: ['lens', 'angle'],
						target: ['lens', 'target']
					},
					columns: [],
					instancesPerRow: 1,
					reviewView: 'color',
					uniforms: [
						['lens', 'eye'],
						['lens', 'target'],
						['lens', 'angle'],
						['motor', 'speed']
					],
					views: [
						{
							enabled: true,
							id: 'depth',
							label: 'Depth'
						},
						{
							enabled: true,
							id: 'color',
							label: 'Color'
						}
					]
				},
				icon: 'media',
				label: 'Camera',
				output: 'triangles',
				renderer: 'background',
				settings: settingsType
			},
			execution: null,
			gatedBy: null,
			handler: null,
			id: 'lens',
			kind: 'contribute',
			major: 2,
			permissions: [],
			variant: null
		},
		{
			contract: 'golden.video.triangles',
			data: {
				program: 'camera.json'
			},
			execution: 'video',
			gatedBy: null,
			handler: null,
			id: 'background',
			kind: 'contribute',
			major: 1,
			permissions: [
				{
					kind: 'gpu',
					scope: 'triangles'
				}
			],
			variant: null
		},
		{
			contract: 'mapgyver.media.source',
			data: {
				category: 'generators',
				editor: 'scene',
				generation: {
					cueFields: [
						{
							alias: 'focusSpeed',
							path: ['focus', 'speed']
						},
						{
							alias: 'travelSpeed',
							path: ['travel', 'speed']
						}
					],
					frameGuides: false,
					frameSize: true,
					referenceImages: true,
					repairs: true,
					inspection: true,
					service: 'lab.rig.plan@1',
					settings: [
						{
							alias: 'lensSpeed',
							path: ['lens', 'speed']
						},
						{
							alias: 'motorSpeed',
							path: ['motor', 'speed']
						},
						{
							alias: 'travelLimit',
							path: ['motor', 'clearance']
						}
					]
				},
				geometry: {
					animation: {
						outputs: [
							{
								from: ['start'],
								mode: 'angular',
								path: ['rotation'],
								property: 'turn',
								role: 'row',
								to: ['end']
							},
							{
								from: ['start'],
								mode: 'linear',
								path: ['lens', 'eye'],
								property: 'pan',
								role: 'camera',
								to: ['end']
							},
							{
								from: ['low'],
								mode: 'linear',
								path: ['lens', 'focus-distance'],
								property: 'focus',
								role: 'camera',
								to: ['high']
							},
							{
								from: ['low'],
								mode: 'linear',
								path: ['motor', 'speed'],
								property: 'speed',
								role: 'global',
								to: ['high']
							}
						],
						progress: ['curve'],
						property: ['property'],
						role: ['role'],
						target: ['target']
					},
					camera: {
						eye: ['lens', 'eye'],
						eyeParent: ['eye-parent'],
						fov: ['lens', 'angle'],
						focus: ['lens', 'focus-distance'],
						target: ['lens', 'target'],
						targetBounds: ['target-bounds'],
						targetParent: ['target-parent']
					},
					collection: ['parts'],
					duplicateKeys: { row: ['copy-key'], track: ['copy-key'] },
					duplicateRows: [{ collection: ['mounts'], owner: ['attached-to'], key: ['copy-key'] }],
					duplicateIndex: {
						collection: ['registers'],
						key: ['copy-key'],
						parent: ['base'],
						rowLink: ['registration'],
						entries: ['links'],
						entryTarget: ['object'],
						entryKey: ['copy-key'],
						exclusions: { collection: ['skips'], key: ['copy-key'] }
					},
					columns: [
						{
							kind: 'world-position'
						},
						{
							kind: 'world-rotation'
						},
						{
							kind: 'world-scale'
						},
						{
							kind: 'bounds-size'
						}
					],
					instancesPerRow: 2,
					reviewView: 'color',
					spatial: {
						boundsCenter: ['center'],
						boundsSize: ['dimensions'],
						drawable: ['visible'],
						parent: ['parent'],
						pivot: ['pivot'],
						position: ['position'],
						rotation: ['rotation'],
						scale: ['scale']
					},
					surface: {
						collection: ['covers'],
						owner: ['part'],
						visible: ['visible'],
						boundsCenter: { path: ['offset'] },
						boundsSize: {
							path: ['dimensions'],
							through: { collection: ['profiles'], link: ['profile'] }
						}
					},
					uniforms: [
						['lens', 'eye'],
						['lens', 'target'],
						['lens', 'angle'],
						['motor', 'speed']
					],
					optionalUniforms: [{ path: ['lens', 'focus-distance'], fallback: [5, 0, 0, 0] }],
					views: [
						{
							enabled: true,
							id: 'depth',
							label: 'Depth'
						},
						{
							enabled: true,
							id: 'color',
							label: 'Color'
						}
					]
				},
				icon: 'media',
				label: 'Inspection rig',
				output: 'triangles',
				proposals: {
					operations: ['create', 'set', 'reference', 'move', 'enable', 'delete', 'rename'],
					reviewMetadata: true,
					timelineAppend: true,
					roots: ['settings', 'layer', 'clip'],
					tools: [
						{
							id: 'calibrate',
							label: 'Calibrate hinge',
							view: 'assembly-tools'
						},
						{
							id: 'refit',
							label: 'Review refit',
							view: 'assembly-tools'
						},
						{
							id: 'clearance',
							label: 'Check clearance',
							view: 'assembly-tools'
						},
						{
							id: 'retire',
							label: 'Retire probes',
							view: 'assembly-tools'
						},
						{
							id: 'cycle',
							label: 'Add probe motion',
							view: 'assembly-tools'
						},
						{
							id: 'sample-assembly',
							label: 'Read sampled assembly',
							view: 'assembly-tools',
							poseSamples: { count: 3, spanSeconds: 1 },
							trackInputs: []
						}
					]
				},
				renderer: 'draw',
				settings: settingsType,
				timeline: {
					clip: 'lab.rig:clip',
					cue: 'lab.rig:cue',
					layer: 'lab.rig:layer',
					tracks: 'tracks'
				}
			},
			execution: null,
			gatedBy: null,
			handler: null,
			id: 'source',
			kind: 'contribute',
			major: 2,
			permissions: [],
			variant: null
		},
		{
			contract: 'golden.video.triangles',
			data: {
				program: 'draw.json'
			},
			execution: 'video',
			gatedBy: null,
			handler: null,
			id: 'draw',
			kind: 'contribute',
			major: 1,
			permissions: [
				{
					kind: 'gpu',
					scope: 'triangles'
				}
			],
			variant: null
		}
	],
	id: 'lab.rig',
	name: 'Inspection',
	permissions: [
		{
			kind: 'gpu',
			required: true,
			scope: 'triangles'
		},
		{
			kind: 'aiGeneration',
			required: false,
			scope: 'plan'
		},
		{
			kind: 'service',
			required: true,
			scope: 'plan'
		},
		{
			kind: 'projectRead',
			required: false,
			scope: 'assembly-tools'
		},
		{
			kind: 'command',
			required: false,
			scope: 'assembly-tools'
		},
		{
			kind: 'projectWrite',
			required: false,
			scope: 'assembly-tools'
		}
	],
	publishes: [
		{
			budget: {
				maxInputBytes: 64,
				maxOutputBytes: 64,
				timeoutMs: 400
			},
			cardinality: 'single',
			classes: ['quickJs'],
			contribution: schema.document(schema.record([schema.field('summary', schema.string(128))])),
			defaultImplementation: null,
			documentation: 'Calibrate a rig angle.',
			fallback: 'rejectInvocation',
			input: schema.document(schema.integer(0, 180)),
			key: 'lab.rig.motion@1',
			minor: 0,
			output: schema.document(schema.integer(0, 180)),
			owner: 'lab.rig',
			participation: ['provide'],
			permissions: [],
			preparation: 'prepare',
			retirement: 'cancel',
			selection: 'none'
		},
		{
			budget: {
				maxInputBytes: 64,
				maxOutputBytes: 64,
				timeoutMs: 400
			},
			cardinality: 'single',
			classes: ['quickJs'],
			contribution: schema.document(schema.record([schema.field('summary', schema.string(128))])),
			defaultImplementation: null,
			documentation: 'Measure the travel of a sensor attached to an inspection hinge.',
			fallback: 'rejectInvocation',
			input: schema.document(
				schema.record([
					schema.field('angleDegrees', schema.number(0, 180)),
					schema.field('leverMetres', schema.number(0, 1000)),
					schema.field('limitMetres', schema.number(0, 1000))
				])
			),
			key: 'lab.rig.sensor-clearance@1',
			minor: 0,
			output: schema.document(
				schema.record([
					schema.field('travelMetres', schema.number(0, 2000)),
					schema.field('withinLimit', schema.boolean())
				])
			),
			owner: 'lab.rig',
			participation: ['provide'],
			permissions: [],
			preparation: 'prepare',
			retirement: 'cancel',
			selection: 'none'
		}
	],
	publishesServices: [
		{
			cancellation: 'cancel',
			effect: 'readOnly',
			key: 'lab.rig.plan@1',
			methods: [
				{
					budget: {
						maxInputBytes: 196608,
						maxOutputBytes: 196608,
						timeoutMs: 400
					},
					handler: 'preflight',
					id: 'preflight',
					input: schema.document(
						schema.record([
							schema.field('lensSpeed', schema.number()),
							schema.field('motorSpeed', schema.number()),
							schema.field('duration', schema.number()),
							schema.field('fps', schema.number()),
							schema.field(
								'frameSize',
								schema.record([
									schema.field('width', schema.number()),
									schema.field('height', schema.number())
								])
							),
							schema.field(
								'cues',
								schema.list(
									schema.record([
										schema.field('at', schema.number()),
										schema.field('focusSpeed', schema.number()),
										schema.field('travelSpeed', schema.number())
									]),
									1024
								)
							),
							schema.field('snapshot', capturedMedia),
							schema.field('repair', repairInput, false),
							schema.field(
								'references',
								schema.list(
									schema.record([
										schema.field('caption', schema.string(8192)),
										schema.field('at', schema.number(), false)
									]),
									8
								),
								false
							),
							schema.field('travelLimit', schema.number())
						])
					),
					output: schema.document(
						schema.record([
							schema.field('request', localRequest),
							schema.field(
								'routes',
								schema.list(
									schema.record([
										schema.field('handle', schema.string(256)),
										schema.field('contract', schema.string(256)),
										schema.field('implementation', schema.string(256)),
										schema.field('revision', schema.string(256))
									]),
									2
								)
							)
						])
					),
					scope: 'plan'
				},
				{
					budget: {
						maxInputBytes: 196608,
						maxOutputBytes: 196608,
						timeoutMs: 400
					},
					handler: 'prepare',
					id: 'prepare',
					input: schema.document(localRequest),
					output: schema.document(
						schema.record([
							schema.field('instructions', schema.string(256)),
							schema.field('input', schema.string(8192))
						])
					),
					scope: 'plan'
				},
				{
					budget: {
						maxInputBytes: 196608,
						maxOutputBytes: 196608,
						timeoutMs: 400
					},
					handler: 'finish',
					id: 'finish',
					input: schema.document(answer),
					output: schema.document(answer),
					scope: 'plan'
				},
				{
					budget: {
						maxInputBytes: 196608,
						maxOutputBytes: 196608,
						timeoutMs: 400
					},
					handler: 'compose-generation',
					id: 'compose-generation',
					input: schema.document(
						schema.record([schema.field('request', localRequest), schema.field('result', answer)])
					),
					output: schema.document(
						schema.record([
							schema.field('changes', changes),
							schema.field('review', reviewDetails, false),
							schema.field('timelineAppend', timelineAppend, false),
							schema.field('inspection', inspectionRequest, false)
						])
					),
					scope: 'plan'
				},
				{
					budget: { maxInputBytes: 196608, maxOutputBytes: 196608, timeoutMs: 400 },
					handler: 'inspect-generation',
					id: 'inspect-generation',
					input: schema.document(
						schema.record([
							schema.field('context', inspectionContext),
							schema.field('observations', stagedObservations)
						])
					),
					output: schema.document(
						schema.record([schema.field('diagnostics', schema.list(report, 256))])
					),
					scope: 'plan'
				}
			],
			minor: 0,
			owner: 'lab.rig'
		}
	],
	requires: [
		{
			id: 'mapgyver.media.source',
			major: 2,
			minMinor: 22,
			owner: null
		},
		{
			id: 'golden.video.triangles',
			major: 1,
			minMinor: 1,
			owner: null
		}
	],
	usesServices: [
		{
			key: 'lab.rig.plan@1',
			methods: ['compose-generation', 'finish', 'inspect-generation', 'preflight', 'prepare'],
			minMinor: 0,
			optional: false,
			owner: 'lab.rig'
		}
	],
	version: '1.4.0',
	views: [
		{
			id: 'assembly-tools',
			label: 'Inspection tools',
			module: 'ui/tools.js',
			target: settingsType
		},
		{
			category: '3D',
			id: 'scene',
			label: '3D Editor',
			module: 'ui/guide.js',
			target: settingsType
		}
	],
	description: 'A two-view inspection rig with typed joints, a sensor and scoped motion proposals.',
	assets: ['draw.json', 'draw.wgsl', 'camera.json', 'camera.wgsl', 'ui/tools.js', 'ui/guide.js'],
	activate(context) {
		context.services.bind('preflight', (input, { features }) => capture(input, features));
		context.services.bind('prepare', ({ summary }) => ({
			instructions: 'Return a hinge angle in degrees.',
			input: summary
		}));
		context.services.bind('finish', (result) => result);
		context.services.bind('compose-generation', (input, { features }) => compose(input, features));
		context.services.bind('inspect-generation', inspect);
	}
});
