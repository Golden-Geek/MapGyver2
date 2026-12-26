import assert from 'node:assert/strict';

export async function qualifyPrevisRevisions({
	client,
	model,
	modelPlan,
	prompt,
	createScene,
	sceneSettings,
	openMediaAction
}) {
	const {
		intent,
		set,
		node,
		child,
		children,
		post,
		refresh,
		native: { page }
	} = client;
	const { media } = await createScene(intent, 'Revision preservation');
	await refresh();
	const settings = () => sceneSettings(client, media);
	const timeline = () => child(node(media), 'timeline');
	const records = (kind) => children(child(settings(), kind));
	const label = (name) => records('entities').find(({ meta }) => meta.label === name);
	const inputs = child(settings(), 'generation');
	const zero = [0, 0, 0];
	const color = [0.2, 0.6, 0.9, 1];
	const branches = [
		{ id: 'flight', label: 'Flight', motion: { property: 'position', to: [3, 0, 0] } },
		{
			id: 'port',
			label: 'Left hinge',
			parent: 'flight',
			motion: { property: 'rotation', to: [0, 45, 0] }
		},
		{
			id: 'starboard',
			label: 'Right hinge',
			parent: 'flight',
			motion: { property: 'rotation', to: [0, -45, 0] }
		},
		...Array.from({ length: 13 }, (_, index) => ({ id: 'panel-' + index, label: 'Panel ' + index }))
	];
	const dialog = page.getByRole('dialog', { name: /Generate.*Revision preservation/ });
	const start = async (interpretation, ...operations) => {
		model.replyWith((payload) => {
			const input = JSON.parse(payload.messages[1].content);
			return modelPlan({
				interpretation,
				operations: operations.map((operation) =>
					typeof operation === 'function' ? operation(input) : operation
				),
				limitations: []
			});
		});
		await openMediaAction('Generate with AI', node(media));
		await dialog.getByRole('button', { name: 'Generate', exact: true }).click();
		await dialog.getByRole('list', { name: 'Proposed changes' }).waitFor();
		await dialog.getByText(interpretation, { exact: true }).waitFor();
	};
	const apply = async () => {
		await dialog.getByRole('button', { name: 'Apply changes', exact: true }).click();
		await dialog.waitFor({ state: 'hidden' });
		await refresh();
	};
	await set(child(inputs, 'brief'), {
		Str: 'Build a flight rig with 16 editable box parts and two hinges.'
	});
	await start('Build the preservation fixture.', {
		kind: 'assembly',
		key: 'flight-rig',
		label: 'Flight rig',
		position: zero,
		rotation: zero,
		parts: branches.map(({ motion, ...part }, index) => ({
			...part,
			position: [index % 4, Math.floor(index / 4), 0],
			rotation: zero,
			shape: 'box',
			size: [1, 0.3, 0.1],
			color,
			...(motion && { motion: { ...motion, startS: 0, endS: 0.5, from: zero } }),
			...(index === 0 && {
				controls: [{ property: 'scale', label: 'Flight scale', min: 0.1, max: 5 }]
			})
		}))
	});
	await apply();
	assert.deepEqual(
		['entities', 'geometries', 'materials', 'surfaces'].map((kind) => records(kind).length),
		[17, 16, 16, 16]
	);
	await set(child(inputs, 'scope'), { Enum: 'add' });
	await set(child(inputs, 'brief'), {
		Str: 'Add a hinged panel from the mechanical panel recipe.'
	});
	await start('Add a recipe origin alongside the flight rig.', {
		kind: 'use-recipe',
		key: 'fixture-panel',
		alias: 'r1',
		position: [8, 0, 0],
		rotation: zero,
		args: [
			{ kind: 'number', key: 'width', unit: 'm', value: 2 },
			{ kind: 'integer', key: 'panels', unit: 'scalar', value: 1 }
		]
	});
	assert.equal(prompt().recipes[0].label, 'Hinged panel bank');
	await apply();
	assert.equal(records('origins').length, 1);
	assert.equal(
		records('controls').some(({ meta }) => meta.label === 'Flight scale'),
		true
	);
	const inactive = label('Panel 12');
	await intent({ kind: 'patchMeta', node: inactive.node_id, patch: { enabled: false } });
	await refresh();
	assert.equal(node(inactive.uuid).meta.enabled, false);
	const trackOf = async (name) => {
		const target = label(name);
		const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
		const track = nodes.find(
			(item) =>
				child(item, 'target')?.data.param?.value.Reference?.uuid === target.uuid &&
				child(item, 'to_vector')
		);
		assert(track, 'Expected a motion track for ' + name);
		return track;
	};
	for (const [name, value] of [
		['Flight', 0.21],
		['Left hinge', 0.35],
		['Right hinge', 0.7]
	]) {
		const curve = child(await trackOf(name), 'progress');
		await intent({
			kind: 'createUserItem',
			parent: curve.node_id,
			node_type: 'animation_curve_key',
			label: 'Authored midpoint',
			initial_params: []
		});
		await refresh();
		const key = children(node(curve.uuid)).find(({ meta }) => meta.label === 'Authored midpoint');
		assert(key);
		await set(child(key, 'position'), { Float: 0.5 });
		await set(child(key, 'value'), { Float: value });
	}

	async function capture() {
		const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
		const byId = new Map(nodes.map((item) => [item.node_id, item]));
		const state = {};
		const visit = (item) => {
			const links = (item.children ?? []).map((id) => byId.get(id));
			state[item.uuid] = {
				label: item.meta.label,
				enabled: item.meta.enabled,
				decl: item.decl_id,
				type: item.node_type,
				children: links.map(({ uuid }) => uuid),
				...(item.data.param && { value: item.data.param.value })
			};
			links.forEach(visit);
		};
		visit(byId.get(settings().node_id));
		visit(byId.get(timeline().node_id));
		return state;
	}

	async function checkOne(label, before, parameter, value) {
		assert.deepEqual(await capture(), before, label + ' staged without changing the saved scene');
		await apply();
		const after = { ...before, [parameter.uuid]: { ...before[parameter.uuid], value } };
		assert.deepEqual(await capture(), after, label + ' changed one value');
		await intent({ kind: 'undo' });
		assert.deepEqual(await capture(), before, label + ' undid in one step');
		await intent({ kind: 'redo' });
		assert.deepEqual(await capture(), after, label + ' redid in one step');
		await refresh();
	}

	await set(child(inputs, 'scope'), { Enum: 'auto' });
	await set(child(inputs, 'brief'), { Str: 'Change only the top sky color to blue.' });
	const sky = child(child(child(settings(), 'world'), 'background'), 'top');
	const beforeSky = await capture();
	await start('Update only the top sky color.', {
		kind: 'revision',
		key: 'blue-sky',
		target: 'scene',
		edit: { action: 'set', field: 'background-top', value: { type: 'color', value: color } }
	});
	assert.equal(prompt().intent.scope, 'edit');
	assert.equal(prompt().revisionTargets, undefined);
	await checkOne('Sky revision', beforeSky, sky, { Color: color });

	const track = await trackOf('Left hinge');
	const curve = child(track, 'progress');
	assert(curve);
	const endpoint = child(track, 'to_vector');
	await set(child(inputs, 'brief'), {
		Str: 'Change the Left hinge rotation endpoint to 72 degrees Y.'
	});
	const beforeHinge = await capture();
	await start('Revise the left hinge endpoint.', ({ revisionTargets }) => {
		const entity = revisionTargets.find(
			({ type, label }) => type === 'entity' && label === 'Left hinge'
		);
		assert(entity);
		assert.deepEqual(entity.geometry[0].size, [1, 0.3, 0.1]);
		const lane = revisionTargets.find(
			({ type, target }) => type === 'track' && target === entity.alias
		);
		assert(lane);
		assert.deepEqual(lane.to, [0, 45, 0]);
		return {
			kind: 'revision',
			key: 'left-hinge',
			target: lane.alias,
			edit: { action: 'track-endpoint', end: 'to', value: { type: 'vector', value: [0, 72, 0] } }
		};
	});
	await checkOne('Hinge revision', beforeHinge, endpoint, { Vec3: [0, 72, 0] });

	const origin = records('origins')[0];
	const width = records('controls').find(({ meta }) => meta.label === 'Panel width');
	const panel = records('surfaces').find(({ meta }) => meta.label === 'Panel face 1');
	const material = node(child(panel, 'material').data.param.value.Reference.uuid);
	const roughness = child(material, 'roughness');
	const dimensions = child(panel, 'dimensions');
	const build = child(origin, 'build_revision');
	assert.equal(dimensions.data.param.value.Vec3[0], 2);
	await intent({ kind: 'patchMeta', node: origin.node_id, patch: { label: 'Bank A generator' } });
	await set(child(width, 'number_value'), { Float: 3 });
	await set(roughness, { Float: 0.41 });
	await set(child(inputs, 'brief'), {
		Str: 'Rebuild Bank A generator using its edited controls.'
	});
	const beforeRebuild = await capture();
	await start('Rebuild the named generator and keep local edits.', ({ generators }) => {
		assert.deepEqual(generators, [{ alias: 'g1', label: 'Bank A generator', available: true }]);
		return { kind: 'rebuild', key: 'rebuild-panels', target: generators[0].alias };
	});
	assert.deepEqual(await capture(), beforeRebuild);
	await apply();
	const afterRebuild = await capture();
	assert.deepEqual(Object.keys(afterRebuild), Object.keys(beforeRebuild));
	assert.equal(afterRebuild[dimensions.uuid].value.Vec3[0], 3);
	assert.equal(afterRebuild[roughness.uuid].value.Float, 0.41);
	assert.equal(afterRebuild[origin.uuid].label, 'Bank A generator');
	assert.equal(afterRebuild[build.uuid].value.Int, beforeRebuild[build.uuid].value.Int + 1);
	for (const item of [endpoint, curve, inactive, sky])
		assert.deepEqual(afterRebuild[item.uuid], beforeRebuild[item.uuid]);
	await intent({ kind: 'undo' });
	assert.deepEqual(await capture(), beforeRebuild);
	await intent({ kind: 'redo' });
	assert.deepEqual(await capture(), afterRebuild);
	await refresh();

	await intent({
		kind: 'createUserItem',
		parent: child(settings(), 'entities').node_id,
		node_type: 'golden.extension.row',
		label: 'Spare bracket',
		initial_params: []
	});
	await refresh();
	const spare = label('Spare bracket');
	const leftParent = child(label('Left hinge'), 'parent');
	const rightParent = child(label('Right hinge'), 'parent');
	const left = label('Left hinge');
	const moving = label('Panel 0');
	const assembly = () => records('entities').find(({ meta }) => meta.label === 'New marker');
	await set(child(inputs, 'brief'), {
		Str: 'Detach Left hinge, attach Right hinge to Left hinge, move Panel 0, add a New marker, and remove Spare bracket.'
	});
	const beforeStructure = await capture();
	const target = (targets, name) =>
		targets.find((row) => row.type === 'entity' && row.label === name).alias;
	const revise =
		(key, name, edit) =>
		({ revisionTargets }) => ({
			kind: 'revision',
			key,
			target: target(revisionTargets, name),
			edit: typeof edit === 'function' ? edit(revisionTargets) : edit
		});
	await start(
		'Preview creation, attachment, motion, and removal as one revision.',
		revise('detach-left', 'Left hinge', { action: 'detach' }),
		revise('attach-right', 'Right hinge', (targets) => ({
			action: 'attach',
			parent: target(targets, 'Left hinge')
		})),
		revise('remove-bracket', 'Spare bracket', { action: 'remove' }),
		revise('add-motion', 'Panel 0', {
			action: 'add-track',
			label: 'Panel lift',
			property: 'position',
			startS: 0,
			endS: 0.5,
			from: zero,
			to: [0, 1, 0]
		}),
		{
			kind: 'assembly',
			key: 'marker',
			label: 'New marker',
			position: zero,
			rotation: zero,
			parts: [
				{
					id: 'dot',
					label: 'Marker dot',
					position: zero,
					rotation: zero,
					shape: 'sphere',
					size: [1, 1, 1],
					color
				}
			]
		}
	);
	await dialog
		.getByRole('listitem')
		.filter({ hasText: /Spare bracket/ })
		.getByText('Removed', { exact: true })
		.waitFor();
	assert.deepEqual(await capture(), beforeStructure);
	await apply();
	assert(!node(spare.uuid));
	assert(assembly());
	assert.equal(
		node(leftParent.uuid).data.param.value.Reference.uuid,
		'00000000-0000-0000-0000-000000000000'
	);
	assert.equal(node(rightParent.uuid).data.param.value.Reference.uuid, left.uuid);
	const lift = await trackOf('Panel 0');
	assert.equal(child(lift, 'target').data.param.value.Reference.uuid, moving.uuid);
	assert.deepEqual(child(lift, 'to_vector').data.param.value.Vec3, [0, 1, 0]);
	const afterStructure = await capture();
	await intent({ kind: 'undo' });
	assert.deepEqual(await capture(), beforeStructure);
	await intent({ kind: 'redo' });
	assert.deepEqual(await capture(), afterStructure);
	await refresh();

	const skyOperation = (target) => ({
		kind: 'revision',
		key: 'revise-sky',
		target,
		edit: {
			action: 'set',
			field: 'background-top',
			value: { type: 'color', value: [0.8, 0.3, 0.2, 1] }
		}
	});
	const command = (name, payload) =>
		page.evaluate(
			({ name, payload }) =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|' + name, payload),
			{ name, payload }
		);
	const review = (request, source = media) => command('media_proposal', { media: source, request });
	const draftReview = async (operation, interpretation) => {
		const input = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'mediaGenerationInputs',
			payload: { media }
		});
		const { session } = await command('capture_media_generation', {
			request: { media, guard: input.guard, expected: [input.provider, input.model], selected: [] }
		});
		model.replyWith(modelPlan({ interpretation, operations: [operation], limitations: [] }));
		const result = await command('generate_media_proposal', { request: { media, session } });
		const inspected = await review({ kind: 'inspect', review: result.review });
		return { token: result.review, session, inspected };
	};
	await set(child(inputs, 'brief'), { Str: 'Change the top sky color again.' });
	const foreign = await draftReview(skyOperation('r999'), 'Try an unknown alias.');
	assert.equal(foreign.inspected.canApply, false);
	assert.match(
		JSON.stringify(foreign.inspected.diff.diagnostics),
		/editable alias from this scene/
	);
	await review({ kind: 'discard', session: foreign.session });
	const stale = await draftReview(skyOperation('scene'), 'Review a new sky.');
	assert.equal(stale.inspected.canApply, true);
	await set(node(roughness.uuid), { Float: 0.52 });
	await assert.rejects(review({ kind: 'apply', review: stale.token }), /changed|stale|current/i);
	await refresh();
	assert.deepEqual(node(sky.uuid).data.param.value.Color, color);

	const otherProject = await draftReview(
		skyOperation('scene'),
		'Review the sky before switching projects.'
	);
	assert.equal(otherProject.inspected.canApply, true);
	await post('project-new', {});
	await refresh();
	assert.equal(node(media), undefined);
	const { media: replacement } = await createScene(intent, 'Independent project');
	await refresh();
	assert.notEqual(replacement, media);
	await assert.rejects(
		review({ kind: 'apply', review: otherProject.token }, replacement),
		/changed|stale|current|unknown|different|scope|media/i
	);
	const otherSky = child(
		child(child(sceneSettings(client, replacement), 'world'), 'background'),
		'top'
	);
	assert.deepEqual(otherSky.data.param.value.Color, [0.16, 0.23, 0.33, 1]);

	return [
		{
			stage: 'revise only the sky and retain authored identities and values',
			assemblyRows: 65,
			capturedNodes: Object.keys(beforeSky).length
		},
		{
			stage: 'revise only the left hinge endpoint and retain the other lanes and curves',
			edited: endpoint.uuid,
			curve: curve.uuid
		},
		{
			stage: 'rebuild the named generator with its existing provider and preserve local overrides',
			origin: origin.uuid,
			from: 2,
			to: 3
		},
		{
			stage: 'preview removal, create geometry, attach, detach, and add motion as one history step',
			removed: spare.uuid,
			motion: lift.uuid
		},
		{
			stage: 'reject unknown aliases and previews from a stale or different project',
			staleHistory: true,
			staleProject: true,
			unknownAlias: true
		}
	];
}
