import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';
import { localGenerationModel } from './local-generation-model.mjs';
import { authoredEntities } from './previs-evaluation-scenes.mjs';
import { qualifyPrevisRevisions } from './previs-revision.mjs';

const [output, publisher, provider] = process.argv.slice(2);
assert(
	output && publisher && provider,
	'Supply an evidence directory and the Previs and Mechanisms archives'
);
const createScene = async (send, label) =>
	(
		await send({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'CreateMediaByType',
				media_type: 'blueprint::extensions::studio.previs:source',
				label
			}
		})
	).reference;
const sceneSettings = ({ child, node }, media) =>
	child(child(node(media), 'parameters'), 'extension_settings');

let baseline;
{
	const old = await openInstalledMedia([{ name: 'previs', archive: resolve(publisher) }], {
		outputDirectory: resolve(output + '-authoring')
	});
	try {
		await old.session();
		const { media } = await createScene(old.intent, 'Saved scene');
		await old.refresh();
		const settings = sceneSettings(old, media);
		const eye = old.child(old.child(settings, 'camera'), 'eye');
		await old.set(eye, { Vec3: [9, 7, -4] });
		const path = join(old.root, 'saved-scene.mapgyver');
		assert((await old.post('project-save', { path })).ok);
		baseline = {
			path,
			media,
			eye: eye.uuid,
			host: old.proof.host,
			archive: old.proof.archives['studio.previs']
		};
	} finally {
		await old.native.close();
	}
}

const client = await openInstalledMedia(
	[
		{ name: 'previs', archive: resolve(publisher) },
		{ name: 'mechanisms', packageId: 'lab.mechanisms', archive: resolve(provider) }
	],
	{ outputDirectory: output }
);
const {
	native,
	root,
	proof,
	errors,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	child,
	children,
	verifyHost
} = client;
const { page } = native;
const model = await localGenerationModel('fixture/previs-planning', {
	check(payload) {
		const { required: fields, properties } = payload.response_format.json_schema.schema;
		const required = fields.toSorted();
		assert.match(payload.messages[0].content, /fixed finish schema/);
		const input = JSON.parse(payload.messages[1].content);
		if (input.stage === 'outline') {
			assert.deepEqual(required, ['decision']);
			const decisions = properties.decision.anyOf.map(({ properties }) => properties);
			const outline = decisions.find(({ kind }) => kind.enum[0] === 'outline');
			assert.equal(outline.items.minItems, 1);
			for (const { properties } of outline.items.items.anyOf) {
				const kind = properties.action.enum[0];
				assert.equal(!!properties.key, kind !== 'camera' && kind !== 'background');
				assert.equal(!!properties.option, kind === 'use-recipe' || kind === 'rebuild');
				if (kind === 'use-recipe')
					assert.deepEqual(
						properties.option.enum,
						input.recipes.map(({ alias }) => alias)
					);
			}
			return;
		}
		assert.deepEqual(
			required,
			required.includes('reviewChecks')
				? [
						'authoring',
						'backgroundGradient',
						'blockingConflict',
						'cameraView',
						'counts',
						'interpretation',
						'limitations',
						'outline',
						'reviewChecks'
					]
				: ['authoring', 'backgroundGradient', 'cameraView', 'interpretation', 'limitations']
		);
		const authoring = properties.authoring.anyOf.map(({ properties }) => properties);
		const scene = authoring.find(({ kind }) => kind.enum[0] === 'scene');
		const settingsOnly = authoring.find(({ kind }) => kind.enum[0] === 'settings-only');
		assert.ok(settingsOnly);
		assert.equal(settingsOnly.operations, undefined);
		if (properties.outline) assert.equal(properties.outline.maxItems, 0);
		const operations = (scene?.operations.items.anyOf ?? []).map(({ properties }) => properties);
		const kinds = operations.flatMap(({ action }) => action.enum);
		assert.ok(!kinds.includes('camera'));
		assert.ok(!kinds.includes('background'));
		const assembly = operations.find(({ action }) => action.enum[0] === 'assembly');
		if (assembly) {
			assert.equal(assembly.parts.items.properties.scale, undefined);
			assert.equal(assembly.copies.maxItems, 1);
			const placements = assembly.assemblyPlacement.anyOf.map(({ properties }) => properties);
			assert.deepEqual(placements[0], { frame: { type: 'string', enum: ['world'] } });
			assert.deepEqual(assembly.parts.items.properties.size.properties.unit.enum, [
				'm',
				'cm',
				'mm'
			]);
		}
		const recipe = operations.find(({ action }) => action.enum[0] === 'use-recipe');
		if (recipe) {
			assert.deepEqual(
				recipe.alias.enum.toSorted(),
				input.recipes.map(({ alias }) => alias).toSorted()
			);
		}
		const editable = (input.revisionTargets ?? []).filter(({ editable }) => editable);
		const endpoint = operations.find(({ action }) => action.enum[0] === 'track-endpoint');
		if (endpoint)
			assert.deepEqual(
				endpoint.target.enum.toSorted(),
				editable
					.filter(({ type, channel }) => type === 'track' && channel)
					.map(({ alias }) => alias)
					.toSorted()
			);
		const revision = operations.find(({ action }) => action.enum[0] === 'revision');
		if (revision) {
			const aliases = editable.map(({ alias }) => alias);
			if (input.intent.scope !== 'revise-shot') aliases.push('scene');
			assert.deepEqual(revision.target.enum.toSorted(), aliases.toSorted());
		}
		if (!input.repair && input.stage === 'expand') {
			const approved = input.outline.items.map(({ kind }) => kind);
			assert.deepEqual(
				[
					...new Set(kinds.map((kind) => (kind === 'track-endpoint' ? 'revision' : kind)))
				].toSorted(),
				[
					...new Set(approved.filter((kind) => kind !== 'camera' && kind !== 'background'))
				].toSorted()
			);
			assert.equal(
				scene?.operations.maxItems ?? 0,
				approved.filter((kind) => kind !== 'camera' && kind !== 'background').length
			);
			assert.equal(properties.cameraView.maxItems, Number(approved.includes('camera')));
			assert.equal(properties.backgroundGradient.maxItems, Number(approved.includes('background')));
		}
		if (input.intent.scope === 'revise-shot') {
			assert.ok(kinds.every((kind) => kind === 'revision'));
			if (revision) {
				const edits = revision.edit.anyOf.map(({ properties }) => properties);
				assert.deepEqual(edits.flatMap(({ action }) => action.enum).toSorted(), [
					'set-framing',
					'set-number'
				]);
			}
			assert.equal(properties.cameraView.items.properties.fov.items.type, 'number');
			assert.equal(properties.cameraView.items.properties.fov.maxItems, 1);
		}
	}
});

const zero = [0, 0, 0];
const color = [0.2, 0.6, 0.9, 1];
const proposal = (operation, interpretation, limitations = []) => ({
	interpretation,
	limitations,
	operations: [operation]
});
const one = (value) => (value === undefined ? [] : [value]);
const distance = (coordinates) => ({ coordinates, unit: 'm' });
const modelPlan = ({
	outline,
	counts = [],
	operations,
	checks = [],
	blockingConflict,
	...notes
}) =>
	outline
		? {
				decision: {
					kind: 'outline',
					summary: outline.summary,
					items: outline.items.map(({ kind: action, key, ...item }) => ({
						action,
						...item,
						...(action !== 'camera' && action !== 'background' && { key })
					}))
				}
			}
		: {
				...notes,
				blockingConflict: one(blockingConflict),
				reviewChecks: checks,
				counts: counts.map(({ excerpt, ...claim }) => ({ ...claim, excerpt: one(excerpt) })),
				backgroundGradient: operations.flatMap(({ kind, top, bottom }) =>
					kind === 'background' ? [{ top: one(top), bottom: one(bottom) }] : []
				),
				cameraView: operations.flatMap((operation) => {
					if (operation.kind !== 'camera') return [];
					const { cuts, follow, eye, target: aim, fov } = operation;
					return [
						{
							eye: one(eye).map(distance),
							aim: one(aim).map(distance),
							fov: one(fov),
							timelineCuts: (cuts ?? []).map(({ eye, target, ...cut }) => ({
								...cut,
								eye: distance(eye),
								aim: distance(target)
							})),
							follow: one(follow)
						}
					];
				}),
				outline: [],
				authoring: modelAuthoring(operations)
			};

function modelAuthoring(operations) {
	const changes = operations
		.filter(({ kind }) => kind !== 'camera' && kind !== 'background')
		.map(({ kind, ...operation }) => {
			if (kind === 'revision' && operation.edit.action === 'track-endpoint') {
				const { action, end, value } = operation.edit;
				return { action, key: operation.key, target: operation.target, end, value };
			}
			if (kind === 'revision' && operation.edit.action === 'set') {
				const { field, value } = operation.edit;
				return {
					...operation,
					action: kind,
					edit: { action: `set-${value.type}`, field, value: value.value }
				};
			}
			if (kind !== 'assembly') return { ...operation, action: kind };
			const { repeat, parts, label: assemblyLabel, position, rotation, ...assembly } = operation;
			return {
				...assembly,
				assemblyLabel,
				assemblyPlacement: [...position, ...rotation].some((value) => value !== 0)
					? { position: distance(position), rotation, frame: 'assembly-local' }
					: { frame: 'world' },
				action: kind,
				copies: one(repeat && { ...repeat, step: distance(repeat.step) }),
				parts: parts.map(
					({
						label: partLabel,
						parent,
						pivot,
						scale,
						wallThickness,
						controls,
						motion,
						...part
					}) => ({
						...part,
						position: distance(part.position),
						size: distance(part.size),
						partLabel,
						parent: one(parent),
						pivot: one(pivot).map(distance),
						wallThickness: one(wallThickness).map((value) => ({ value, unit: 'm' })),
						controls: one(
							controls?.map((control) =>
								control.property === 'scale' ? { ...control, initial: one(scale) } : control
							)
						),
						motion: one(motion).map(({ property: channel, from, to, ...timing }) => ({
							...timing,
							channel,
							from: channel === 'position' ? distance(from) : from,
							to: channel === 'position' ? distance(to) : to
						}))
					})
				)
			};
		});
	return changes.length ? { kind: 'scene', operations: changes } : { kind: 'settings-only' };
}
const prompt = () => {
	const text = model.calls.at(-1).messages[1].content;
	assert.doesNotMatch(
		text,
		/studio\.previs|lab\.mechanisms|[a-f\d]{8}(?:-[a-f\d]{4}){3}-[a-f\d]{12}/i
	);
	return JSON.parse(text);
};

try {
	await session();
	{
		assert.equal(baseline.host, proof.host);
		assert.equal(baseline.archive, proof.archives['studio.previs']);
		assert.equal((await post('project-load', { path: baseline.path })).path, baseline.path);
		await refresh();
		const settings = sceneSettings({ child, node }, baseline.media);
		const eye = child(child(settings, 'camera'), 'eye');
		assert.equal(eye.uuid, baseline.eye);
		assert.deepEqual(eye.data.param.value.Vec3, [9, 7, -4]);
		const generation = child(settings, 'generation');
		assert.equal(generation.meta.can_be_disabled, false);
		assert.equal(child(generation, 'brief').data.param.value.Str, '');
		assert.equal(child(generation, 'scope').data.param.value.Enum, 'auto');
		assert.equal(child(generation, 'planning').data.param.value.Enum, 'auto');
		proof.reopened = {
			archive: baseline.archive,
			settingsRestored: true,
			cameraIdentityPreserved: true
		};
	}
	await refresh();
	const preferences = await post('snapshot', { scope: 'wholeGraph' });
	const providers = preferences.nodes.find((item) => item.decl_id === 'ai_providers');
	await set(child(providers, 'provider'), { Enum: 'lm_studio' });
	const local = child(providers, 'lm_studio');
	await set(child(local, 'port'), { Int: model.port });
	await set(child(local, 'model'), { Str: model.model });
	await set(child(local, 'retry_invalid'), { Bool: false });

	const reference = await createScene(intent, 'Planning review');
	await refresh();
	const media = () => node(reference.media);
	const settings = () => sceneSettings({ child, node }, reference.media);
	const entities = (scene) => authoredEntities(children, child(scene, 'entities'));
	const count = (kind) =>
		kind === 'entities' ? entities(settings()).length : children(child(settings(), kind)).length;
	const brief = async (value, fields = {}) => {
		const inputs = child(settings(), 'generation');
		await set(child(inputs, 'brief'), { Str: value });
		for (const [field, next] of Object.entries(fields)) await set(child(inputs, field), next);
	};
	const review = page.getByRole('dialog', { name: /Generate.*Planning review/ });
	const openMediaAction = async (name, source = media()) => {
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		await page
			.locator(`section[data-panel-id="media-manager"] [data-tree-node-id="${source.node_id}"]`)
			.first()
			.getByRole('button', { name, exact: true })
			.click();
	};
	const start = async (draft) => {
		model.replyWith(modelPlan(draft));
		await openMediaAction('Generate with AI');
		await review.getByRole('button', { name: 'Generate', exact: true }).click();
	};
	const apply = async (surfaces, entities) => {
		await review.getByRole('button', { name: 'Apply changes', exact: true }).click();
		await review.waitFor({ state: 'hidden' });
		for (let retry = 0; retry < 40; retry++) {
			await refresh();
			if (count('surfaces') === surfaces && count('entities') === entities) break;
			await delay(100);
		}
		assert.equal(count('surfaces'), surfaces);
		assert.equal(count('entities'), entities);
	};

	await brief('One selenocarp, two visible parts, three instances.', {
		subjects: { Int: 1 },
		parts: { Int: 6 },
		instances: { Int: 3 },
		still: { Bool: true }
	});
	await start(
		proposal(
			{
				kind: 'assembly',
				key: 'selenocarp',
				label: 'Selenocarp',
				position: zero,
				rotation: zero,
				repeat: { count: 3, step: [3, 0, 0] },
				parts: [
					{
						id: 'shell',
						label: 'Shell',
						position: zero,
						rotation: zero,
						shape: 'sphere',
						size: [1, 1, 1],
						color
					},
					{
						id: 'stem',
						label: 'Stem',
						parent: 'shell',
						position: [0, 0.5, 0],
						rotation: zero,
						shape: 'cylinder',
						size: [0.1, 0.5, 0.1],
						controls: [
							{
								property: 'rotation',
								label: 'Stem rotation',
								min: [-90, -90, -90],
								max: [90, 90, 90]
							}
						],
						color
					}
				]
			},
			'Selenocarp interpreted as a shell with a stem.',
			['Shape is an editable approximation.']
		)
	);
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	await review
		.getByText('Selenocarp interpreted as a shell with a stem.', { exact: true })
		.waitFor();
	assert.equal(prompt().intent.scope, 'create');
	assert.equal(prompt().intent.still, true);
	assert.equal(count('surfaces'), 0);
	await apply(6, 9);
	assert.equal(count('controls'), 3);
	const stemControl = children(child(settings(), 'controls'))[0];
	const stem = child(stemControl, 'target').data.param.value.Reference.uuid;
	await set(child(stemControl, 'vector_value'), { Vec3: [0, 20, 0] });
	await refresh();
	assert.deepEqual(child(node(stem), 'rotation').data.param.value.Vec3, [0, 20, 0]);
	proof.cases.push(
		'review and apply a free-named still assembly with distinct counts and a live control'
	);

	await brief('Only change the backdrop to blue.', {
		subjects: { Int: 0 },
		parts: { Int: 0 },
		instances: { Int: 0 }
	});
	await start(
		proposal({ kind: 'background', top: color, bottom: [0, 0, 0.2, 1] }, 'Blue backdrop.')
	);
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.equal(prompt().intent.scope, 'edit');
	assert.deepEqual(prompt().recipes, []);
	await apply(6, 9);
	const background = child(child(settings(), 'world'), 'background');
	assert.equal(child(background, 'kind').data.param.value.Enum, 'gradient');
	assert.deepEqual(child(background, 'top').data.param.value.Color, color);
	proof.cases.push('update only the world under the existing scene’s default edit scope');

	const authoredIds = () => entities(settings()).map(({ uuid }) => uuid);
	const beforeShot = authoredIds();
	await brief('Aim at the centre from [5, 4, -9] with a 40 degree vertical field of view.', {
		scope: { Enum: 'revise-shot' }
	});
	await start(
		proposal({ kind: 'camera', eye: [5, 4, -9], target: zero, fov: 40 }, 'Revise the output shot.')
	);
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.equal(prompt().intent.scope, 'revise-shot');
	await apply(6, 9);
	const revisedCamera = child(settings(), 'camera');
	assert.deepEqual(child(revisedCamera, 'eye').data.param.value.Vec3, [5, 4, -9]);
	assert.equal(child(revisedCamera, 'fov').data.param.value.Float, 40);
	assert.deepEqual(authoredIds(), beforeShot);
	proof.cases.push('apply a shot revision and keep the authored assembly identities');
	const cameraFields = () =>
		Object.fromEntries(
			children(child(settings(), 'camera')).map((parameter) => [
				parameter.uuid,
				parameter.data.param?.value
			])
		);
	const beforeLens = cameraFields();
	const lens = child(revisedCamera, 'fov');
	await brief(
		'Change only the vertical field of view to 36 degrees. Retain the framing and focus.'
	);
	await start(proposal({ kind: 'camera', fov: 36 }, 'Change the output lens.'));
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	await apply(6, 9);
	assert.deepEqual(cameraFields(), { ...beforeLens, [lens.uuid]: { Float: 36 } });
	assert.deepEqual(authoredIds(), beforeShot);
	proof.cases.push('apply a lens-only edit and retain all other authored camera parameters');

	await brief('Add a 2 metre hinged panel from the mechanical recipe.', {
		scope: { Enum: 'add' },
		subjects: { Int: 1 },
		parts: { Int: 1 }
	});
	await start(
		proposal(
			{
				kind: 'use-recipe',
				key: 'panel-bank',
				alias: 'r1',
				position: zero,
				rotation: zero,
				args: [
					{ kind: 'number', key: 'width', unit: 'm', value: 2 },
					{ kind: 'integer', key: 'panels', unit: 'scalar', value: 1 }
				]
			},
			'One hinged panel.'
		)
	);
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.deepEqual(
		prompt().recipes.map(({ alias, label }) => ({ alias, label })),
		[{ alias: 'r1', label: 'Hinged panel bank' }]
	);
	await review.getByText('Source and resource estimates').click();
	await review.getByText('lab.mechanisms:hinged-panels', { exact: false }).waitFor();
	assert.equal(count('surfaces'), 6);
	await apply(7, 12);
	proof.cases.push('review and apply the exact installed recipe behind the local alias');

	await brief('Add a moving tripleleaf and a separate plinth. Review their structure first.', {
		planning: { Enum: 'outline' },
		still: { Bool: false },
		subjects: { Int: 2 },
		parts: { Int: 3 }
	});
	const summary = 'A plate supports a turning leaf beside a still plinth.';
	const outline = {
		summary,
		items: [
			{
				key: 'tripleleaf',
				kind: 'assembly',
				label: 'Tripleleaf',
				description: 'A plate with a leaf turning about its local pivot.'
			},
			{
				key: 'plinth',
				kind: 'assembly',
				label: 'Plinth',
				description: 'One separate, stationary block.'
			}
		]
	};
	await start({ interpretation: summary, limitations: [], operations: [], outline });
	await review.getByRole('button', { name: 'Approve outline and expand' }).waitFor();
	await review.getByText(summary, { exact: true }).waitFor();
	assert.equal(await review.getByRole('button', { name: 'Apply changes' }).count(), 0);
	assert.equal(prompt().stage, 'outline');
	const outlineRequests = model.calls.length;
	assert.equal(count('surfaces'), 7);
	const expansion = proposal(
		{
			kind: 'assembly',
			key: 'tripleleaf',
			label: 'Tripleleaf',
			position: zero,
			rotation: zero,
			parts: [
				{
					id: 'plate',
					label: 'Plate',
					position: zero,
					rotation: zero,
					shape: 'box',
					size: [1, 0.1, 1],
					color
				},
				{
					id: 'leaf',
					label: 'Leaf',
					parent: 'plate',
					position: [0, 0.4, 0],
					rotation: zero,
					shape: 'box',
					size: [0.2, 0.7, 0.45],
					color,
					motion: { property: 'rotation', startS: 0, endS: 1, from: zero, to: [0, 90, 0] }
				}
			]
		},
		'The leaf turns with a local rotation track. The plinth remains still.'
	);
	expansion.operations.push({
		kind: 'assembly',
		key: 'plinth',
		label: 'Plinth',
		position: [2, 0, 0],
		rotation: zero,
		parts: [
			{
				id: 'block',
				label: 'Block',
				position: zero,
				rotation: zero,
				shape: 'box',
				size: [1, 0.5, 1],
				color
			}
		]
	});
	expansion.checks = [
		{
			kind: 'hinge',
			subject: 'tripleleaf/leaf',
			axis: 'y',
			minDegrees: 0,
			maxDegrees: 90,
			startS: 0,
			endS: 1
		},
		{
			kind: 'hold',
			subject: 'plinth',
			toleranceMetres: 0.001,
			toleranceDegrees: 0.001,
			startS: 0,
			endS: 1
		},
		{
			kind: 'timing',
			subject: 'tripleleaf/leaf',
			property: 'rotation',
			intervals: [{ startS: 0, endS: 1 }]
		}
	];
	model.replyWith(modelPlan(expansion));
	assert.equal(model.calls.length, outlineRequests);
	await review.getByRole('button', { name: 'Approve outline and expand' }).click();
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.equal(model.calls.length, outlineRequests + 1);
	await review.getByText(/^Reviewed \d+ sampled poses/).waitFor();
	assert.equal(prompt().stage, 'expand');
	assert.deepEqual(prompt().outline, outline);
	assert.equal(count('surfaces'), 7);
	await apply(10, 17);
	const timeline = child(media(), 'timeline');
	const trackRows = children(timeline)
		.filter(({ node_type }) => node_type === 'golden.timeline.clips')
		.flatMap(children)
		.filter(({ node_type }) => node_type === 'golden.timeline.clip')
		.flatMap((clip) => children(child(child(clip, 'extension_settings'), 'tracks')));
	assert.equal(trackRows.length, 1);
	const leaf = entities(settings()).find(({ meta }) => meta.label === 'Leaf');
	const plate = entities(settings()).find(({ meta }) => meta.label === 'Plate');
	const sample = async (positionMs) => {
		await set(child(timeline, 'position_ms'), { Float: positionMs });
		const pose = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spatialScene',
			payload: { media: media().node_id }
		});
		assert.equal(Number(pose.at), positionMs * 1e6);
		return pose.graph;
	};
	const rotation = (graph, row) => graph.find(({ id }) => id === row.uuid).rotation;
	const initial = await sample(0);
	const halfway = await sample(500);
	assert.deepEqual(rotation(initial, plate), rotation(halfway, plate));
	const similarity = Math.abs(
		rotation(initial, leaf).reduce(
			(sum, component, index) => sum + component * rotation(halfway, leaf)[index],
			0
		)
	);
	assert(
		Math.abs(similarity - Math.cos(Math.PI / 8)) < 0.02,
		'The leaf must turn 45 degrees relative to its stationary parent'
	);
	const leafBounds = (graph) => graph.find(({ id }) => id === leaf.uuid).bounds;
	assert(leafBounds(initial));
	assert(leafBounds(halfway));
	assert.notDeepEqual(leafBounds(initial), leafBounds(halfway));
	proof.sampledBounds = { initial: leafBounds(initial), halfway: leafBounds(halfway) };
	proof.cases.push('approve a two-part outline and sample the expanded moving hierarchy');

	await brief('Replace the authored scene with a single obelisk.', {
		scope: { Enum: 'replace' },
		planning: { Enum: 'auto' },
		subjects: { Int: 1 },
		parts: { Int: 1 },
		still: { Bool: true }
	});
	await start(
		proposal(
			{
				kind: 'assembly',
				key: 'obelisk',
				label: 'Obelisk',
				position: zero,
				rotation: zero,
				parts: [
					{
						id: 'stone',
						label: 'Stone',
						position: zero,
						rotation: zero,
						shape: 'cone',
						size: [1, 3, 1],
						color
					}
				]
			},
			'A single obelisk replaces the authored assemblies.'
		)
	);
	await review.getByRole('list', { name: 'Proposed changes' }).waitFor();
	await review.getByText(/Removes \d+ authored items/).waitFor();
	assert.equal(prompt().intent.scope, 'replace');
	assert.equal(count('surfaces'), 10);
	assert(node(trackRows[0].uuid));
	await apply(1, 2);
	assert.equal(node(trackRows[0].uuid), undefined);
	assert(node(timeline.uuid));
	proof.cases.push('preview scene and track losses before applying an explicit replacement');

	const configure = (width, height) =>
		intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'ConfigureMediaResolution',
				media: reference.media,
				size: { kind: 'Fixed', extent: { width, height } }
			}
		});
	const french = 'Cadrez le transporteur de 150 × 50 × 60 m à 10° avec une marge de 10 %.';
	await brief(french);
	const carrier = proposal(
		{
			kind: 'assembly',
			key: 'transporteur',
			label: 'Transporteur',
			position: [0, 40, 0],
			rotation: zero,
			parts: [
				{
					id: 'coque',
					label: 'Coque',
					position: zero,
					rotation: zero,
					shape: 'box',
					size: [150, 50, 60],
					color
				}
			]
		},
		'Le transporteur est cadré avec son objectif de 10°.'
	);
	carrier.operations.push({
		kind: 'camera',
		eye: [0, 40, -900],
		target: [0, 40, 0],
		fov: 10
	});
	carrier.checks = [
		{ kind: 'framing', subjects: ['transporteur'], startS: 0, endS: 1, margin: 0.1 }
	];
	await configure(384, 480);
	await start(carrier);
	const framing = review.getByText(/The far clip allows less than 970\.00 m/).first();
	await framing.waitFor();
	assert.equal(prompt().intent.brief, french);
	assert.equal(await review.getByRole('button', { name: 'Apply changes' }).count(), 0);
	const conflict = await framing.innerText();
	await review.getByRole('button', { name: 'Cancel', exact: true }).click();
	await review.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(count('surfaces'), 1);
	await configure(350, 270);
	const shortCamera = structuredClone(carrier);
	shortCamera.operations[1].eye = [0, 40, -200];
	await start(shortCamera);
	await review.getByText('extension:studio.previs · bounds-screen-clip', { exact: true }).waitFor();
	assert.equal(await review.getByRole('button', { name: 'Apply changes' }).count(), 0);
	const patch = modelPlan(
		proposal(carrier.operations[1], 'The camera backs up and retains the 10° lens.')
	);
	model.replyWith({
		interpretation: patch.interpretation,
		limitations: patch.limitations,
		authoring: patch.authoring,
		backgroundGradient: patch.backgroundGradient,
		cameraView: patch.cameraView
	});
	await review.getByRole('button', { name: 'Request repair', exact: true }).click();
	await review.getByText('The repair improved the proposal.', { exact: true }).waitFor();
	const feedback = prompt().repair;
	assert.deepEqual(
		feedback.operations.map(({ kind }) => kind),
		['camera']
	);
	assert.deepEqual(feedback.keep, ['transporteur']);
	assert.equal(feedback.issues[0].code, 'bounds-screen-clip');
	assert.deepEqual(feedback.requirements, carrier.checks);
	await review
		.getByText('Reviewed 9 sampled poses. Changes between samples can be missed.', { exact: true })
		.waitFor();
	await apply(1, 2);
	const auditedCamera = child(settings(), 'camera');
	assert.equal(child(auditedCamera, 'fov').data.param.value.Float, 10);
	assert.deepEqual(child(auditedCamera, 'eye').data.param.value.Vec3, [0, 40, -900]);
	proof.cases.push({ stage: 'review the French carrier brief on both outputs', conflict, fov: 10 });

	await brief('Cut to the new view at 0.5 seconds and keep the carrier.', {
		scope: { Enum: 'revise-shot' },
		subjects: { Int: 0 },
		parts: { Int: 0 },
		still: { Bool: false }
	});
	const cut = { atS: 0.5, eye: [200, 45, -800], target: [0, 40, 0], fov: 30 };
	const cutDraft = proposal(
		{
			kind: 'camera',
			eye: [0, 40, -900],
			target: [0, 40, 0],
			fov: 10,
			cuts: [cut]
		},
		'A hard cut changes the view halfway through the shot.'
	);
	const retained = authoredIds();
	await start(cutDraft);
	await review
		.getByText('Reviewed 2 sampled poses. Changes between samples can be missed.', { exact: true })
		.waitFor();
	await apply(1, 2);
	const cameraAt = async (positionMs) => {
		await set(child(timeline, 'position_ms'), { Float: positionMs });
		const pose = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spatialScene',
			payload: { media: media().node_id }
		});
		return pose.guides;
	};
	const fps = child(timeline, 'fps').data.param.value.Int;
	const previousView = await cameraAt(500 - 1000 / fps);
	const cutView = await cameraAt(500);
	assert.deepEqual(previousView.eye, [0, 40, -900]);
	assert.equal(previousView.fov, 10);
	assert.deepEqual(cutView.eye, cut.eye);
	assert.equal(cutView.fov, cut.fov);
	assert.deepEqual(authoredIds(), retained);
	proof.cases.push({
		stage: 'stage and apply a hard camera cut',
		before: previousView.eye,
		after: cutView.eye
	});

	const empty = await createScene(intent, 'Empty environment');
	await refresh();
	const environment = () => sceneSettings({ child, node }, empty.media);
	const environmentInputs = child(environment(), 'generation');
	await set(child(environmentInputs, 'brief'), { Str: 'A violet gradient sky in an empty scene.' });
	await set(child(environmentInputs, 'subjects'), { Int: 0 });
	await set(child(environmentInputs, 'parts'), { Int: 0 });
	model.replyWith(
		modelPlan(
			proposal(
				{
					kind: 'background',
					top: [0.2, 0.1, 0.4, 1],
					bottom: [0.05, 0.02, 0.1, 1]
				},
				'An empty gradient environment.'
			)
		)
	);
	await openMediaAction('Generate with AI', node(empty.media));
	const environmentReview = page.getByRole('dialog', { name: /Generate.*Empty environment/ });
	await environmentReview.getByRole('button', { name: 'Generate', exact: true }).click();
	await environmentReview.getByText('An empty gradient environment.', { exact: true }).waitFor();
	assert.equal(prompt().intent.scope, 'create');
	await environmentReview.getByRole('button', { name: 'Apply changes', exact: true }).click();
	await environmentReview.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(children(child(environment(), 'entities')).length, 0);
	assert.equal(children(child(environment(), 'surfaces')).length, 0);
	assert.equal(
		child(child(child(environment(), 'world'), 'background'), 'kind').data.param.value.Enum,
		'gradient'
	);
	proof.cases.push('review and apply an environment-only brief without adding geometry');
	await set(child(environmentInputs, 'brief'), {
		Str: 'Follow the moving marker with the output camera.'
	});
	await set(child(environmentInputs, 'subjects'), { Int: 1 });
	await set(child(environmentInputs, 'parts'), { Int: 1 });
	model.replyWith(
		modelPlan({
			interpretation: 'The output camera follows the marker in its local frame.',
			limitations: [],
			operations: [
				{
					kind: 'assembly',
					key: 'marker',
					label: 'Marker assembly',
					position: zero,
					rotation: zero,
					parts: [
						{
							id: 'body',
							label: 'Moving marker',
							shape: 'box',
							size: [1, 1, 1],
							position: zero,
							rotation: zero,
							color,
							motion: { property: 'position', startS: 0, endS: 1, from: zero, to: [2, 0, 0] }
						}
					]
				},
				{
					kind: 'camera',
					eye: [0, 2, -6],
					target: zero,
					fov: 40,
					follow: { source: 'part', target: 'Moving marker' }
				}
			]
		})
	);
	await openMediaAction('Generate with AI', node(empty.media));
	await environmentReview.getByRole('button', { name: 'Generate', exact: true }).click();
	await environmentReview
		.getByText('The output camera follows the marker in its local frame.', { exact: true })
		.waitFor();
	await environmentReview.getByRole('button', { name: 'Apply changes', exact: true }).click();
	await environmentReview.waitFor({ state: 'hidden' });
	await refresh();
	const moving = entities(environment()).find(({ meta }) => meta.label === 'Moving marker');
	assert.ok(moving);
	const outputCamera = child(environment(), 'camera');
	for (const field of ['eye_parent', 'target_parent'])
		assert.equal(child(outputCamera, field).data.param.value.Reference.uuid, moving.uuid);
	const followAt = async (ms) => {
		await set(child(child(node(empty.media), 'timeline'), 'position_ms'), { Float: ms });
		return (
			await intent({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'spatialScene',
				payload: { media: node(empty.media).node_id }
			})
		).guides;
	};
	const followStart = await followAt(0);
	const followMiddle = await followAt(500);
	assert.deepEqual(followStart.eye, [0, 2, -6]);
	assert.deepEqual(followMiddle.eye, [1, 2, -6]);
	assert.deepEqual(followMiddle.target, [1, 0, 0]);
	proof.cases.push('stage a live camera follow through typed references to a generated entity');
	proof.cases.push(
		...(await qualifyPrevisRevisions({
			client,
			model,
			modelPlan,
			prompt,
			createScene,
			sceneSettings,
			openMediaAction
		}))
	);

	await verifyHost();
	assert.deepEqual(errors, []);
} catch (error) {
	const dialog = await page.getByRole('dialog').allTextContents();
	proof.failure = {
		error: String(error),
		dialog,
		modelCalls: model.calls.length,
		uiErrors: errors
	};
	console.error(JSON.stringify(proof.failure));
	await writeFile(join(root, 'app.log'), native.log());
	throw error;
} finally {
	await writeFile(join(root, 'previs-generation.json'), JSON.stringify(proof, null, 2));
	await model.close();
	await native.close();
}
