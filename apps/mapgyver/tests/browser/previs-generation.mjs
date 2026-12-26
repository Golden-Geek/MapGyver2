import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';
import { localGenerationModel } from './local-generation-model.mjs';
import { qualifyPrevisRevisions } from './previs-revision.mjs';

const [output, publisher, provider, previous] = process.argv.slice(2);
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
if (previous) {
	const old = await openInstalledMedia([{ name: 'previs', archive: resolve(previous) }], {
		outputDirectory: resolve(output + '-previous')
	});
	try {
		await old.session();
		const { media } = await createScene(old.intent, 'Saved scene');
		await old.refresh();
		const settings = sceneSettings(old, media);
		assert.equal(old.child(settings, 'generation'), undefined);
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
		const required = payload.response_format.json_schema.schema.required.toSorted();
		assert.deepEqual(
			required,
			required.includes('checks')
				? ['checks', 'inferredCounts', 'interpretation', 'limitations', 'operations', 'outline']
				: ['interpretation', 'limitations', 'operations']
		);
		assert.match(payload.messages[0].content, /fixed finish schema/);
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
const modelPlan = ({ outline, inferredCounts, operations, checks = [], ...notes }) => ({
	...notes,
	checks,
	inferredCounts: one(inferredCounts),
	outline: one(
		outline && {
			...outline,
			items: outline.items.map(({ option, ...item }) => ({ ...item, option: one(option) }))
		}
	),
	operations: operations.map((operation) => {
		if (operation.kind === 'camera') {
			const { cuts, ...base } = operation;
			return { ...base, cuts: one(cuts) };
		}
		if (operation.kind !== 'assembly') return operation;
		const { repeat, parts, ...assembly } = operation;
		return {
			...assembly,
			repeat: one(repeat),
			parts: parts.map(({ parent, pivot, scale, controls, motion, ...part }) => ({
				...part,
				parent: one(parent),
				pivot: one(pivot),
				scale: one(scale),
				controls: one(controls),
				motion: one(motion)
			}))
		};
	})
});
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
	if (baseline) {
		assert.equal(baseline.host, proof.host);
		assert.notEqual(baseline.archive, proof.archives['studio.previs']);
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
		proof.upgrade = {
			previousArchive: baseline.archive,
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

	const reference = await createScene(intent, 'Planning review');
	await refresh();
	const media = () => node(reference.media);
	const settings = () => sceneSettings({ child, node }, reference.media);
	const count = (kind) => children(child(settings(), kind)).length;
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

	const authoredIds = () => children(child(settings(), 'entities')).map(({ uuid }) => uuid);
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

	await brief('Add a 2 metre hinged panel from the mechanical recipe.', {
		scope: { Enum: 'add' },
		subjects: { Int: 1 },
		parts: { Int: 1 }
	});
	await openMediaAction('Open Scene tools');
	const pickerTitle = 'Choose recipe for generation';
	await page.getByRole('button', { name: pickerTitle, exact: true }).click();
	const picker = page.getByRole('dialog', { name: pickerTitle, exact: true });
	const recipes = picker.getByRole('region', { name: 'Recipes', exact: true });
	await recipes.getByRole('button', { name: 'Add recipes', exact: true }).click();
	await recipes.getByRole('combobox').selectOption({
		label: 'Hinged panel bank · lab.mechanisms:hinged-panels'
	});
	await picker.getByRole('button', { name: 'Preview', exact: true }).click();
	await picker.getByRole('button', { name: 'Apply changes', exact: true }).click();
	await picker.waitFor({ state: 'hidden' });
	await refresh();
	assert.match(
		child(child(settings(), 'generation'), 'recipe').data.param.value.Str,
		/^lab\.mechanisms:hinged-panels\|[a-f\d]{64}$/
	);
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
	assert.equal(prompt().requiredRecipe, 'r1');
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
	await set(child(child(settings(), 'generation'), 'recipe'), { Str: '' });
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
	const leaf = children(child(settings(), 'entities')).find(({ meta }) => meta.label === 'Leaf');
	const plate = children(child(settings(), 'entities')).find(({ meta }) => meta.label === 'Plate');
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
		operations: patch.operations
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
	cutDraft.checks = [{ kind: 'cut', ...cut }];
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
