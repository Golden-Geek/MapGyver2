// Both packages install after the host build and use the same media operations.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openInstalledMedia } from './installed-media.mjs';

const cases = [
	{ name: 'enamel', view: 'camera', eye: 'eye', tracks: 'coats' },
	{ name: 'fold', view: 'view', eye: 'origin', tracks: 'creases' }
];
const {
	native,
	session,
	post,
	intent,
	refresh,
	node,
	children,
	child,
	set,
	root,
	proof,
	verifyHost,
	errors
} = await openInstalledMedia(cases);
const request = (operation, payload) => ({
	kind: 'invokeAppOperation',
	namespace: 'mapgyver.media',
	operation,
	payload
});
const operation = (name, payload) => intent(request(name, payload));
const items = (n, kind) => children(n).filter((c) => c.node_type === 'golden.timeline.' + kind);
const fields = (n) => child(n, 'extension_settings');
const val = (n, key) => child(n, key).data.param.value;
const create = (parent, type) =>
	intent({
		kind: 'createUserItem',
		parent: parent.node_id,
		node_type: 'golden.timeline.' + type,
		initial_params: []
	});
const parameter = (value) => ({ parameter: value });
const project = path.join(root, 'Patches.mapgyver');
const persisted = [];
try {
	await session();
	await native.page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').waitFor();
	for (const { name, view, eye, tracks } of cases) {
		const {
			reference: { media }
		} = await operation('edit', {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::studio.' + name + ':source',
			label: name
		});
		await refresh();
		const sequence = () => items(node(media), 'sequence')[0];
		const layers = () => items(sequence(), 'clips');
		const settings = () => fields(child(node(media), 'parameters'));
		await create(child(sequence(), 'cues'), 'cue');
		await refresh();
		const cue = items(child(sequence(), 'cues'), 'cue')[0];
		const line = child(fields(cue), 'instruction');
		await set(line, { Str: 'First draft' });
		await create(sequence(), 'clips');
		await refresh();
		const first = layers()[0].uuid;
		const read = () =>
			operation('extensionInputs', {
				media,
				settings: [[view, eye]],
				cueFields: [['instruction']]
			});
		const start = await read();
		assert.equal(start.timeline.cues[0].id, cue.uuid);
		assert.deepEqual(start.timeline.cues[0].values, [{ Str: 'First draft' }]);
		const position = [3, 2, -5];
		const settingsPatch = { [view]: { folder: { [eye]: parameter({ Vec3: position }) } } };
		if (name === 'enamel')
			settingsPatch.tiles = { collection: [0.2, 0.6].map((z) => ({ z: parameter({ Float: z }) })) };
		const clip = (label, frame) => ({
			label,
			startFrame: frame,
			endFrame: frame + 60,
			fields: {
				[tracks]: {
					collection:
						name === 'enamel'
							? [{}, {}]
							: [0.25, 0.75].map((amount) => ({ amount: parameter({ Float: amount }) }))
				}
			}
		});
		const draft = {
			media,
			guard: start.guard,
			settings: settingsPatch,
			layers: [
				{
					label: 'Lead',
					fields: { group: parameter({ Int: 3 }) },
					clips: [clip('A', 30), clip('B', 75)]
				},
				{ label: 'Follow', fields: {}, clips: [clip('C', 75)] }
			]
		};
		const rejected = async (patch, pattern) => {
			const result = await post('intent', request('applyExtensionPatch', patch));
			assert(!result.success, JSON.stringify(result));
			assert.match(result.error_message, pattern);
			await refresh();
			assert.equal(layers()[0].uuid, first);
			assert.deepEqual(val(child(settings(), view), eye), start.settings[0]);
		};
		await set(line, { Str: 'Revised' });
		await rejected(draft, /changed/i);
		const current = await read();
		draft.guard = current.guard;
		await intent({ kind: 'beginEdit', client_edit_id: 'gesture' });
		try {
			await rejected(draft, /finish the current edit/i);
		} finally {
			await intent({ kind: 'endEdit', client_edit_id: 'gesture' });
		}
		const invalid = structuredClone(draft);
		invalid.layers[1].clips[0].fields[tracks].collection[1].amount = parameter({ Bool: false });
		await rejected(invalid, /exact|initializer/i);
		const offEnd = structuredClone(draft);
		offEnd.layers[1].clips[0].endFrame = 999999;
		await rejected(offEnd, /sequence/i);
		assert.deepEqual(await operation('validateExtensionPatch', draft), { valid: true });
		assert.deepEqual(await read(), current);
		await operation('applyExtensionPatch', draft);
		await refresh();
		const verify = () => {
			assert.equal(layers().length, 2);
			assert.equal(node(first), undefined);
			assert.deepEqual(val(child(settings(), view), eye), { Vec3: position });
			assert.equal(val(fields(node(cue.uuid)), 'instruction').Str, 'Revised');
			assert.equal(val(fields(layers()[0]), 'group').Int, 3);
			if (name === 'enamel')
				assert.deepEqual(
					children(child(settings(), 'tiles')).map((row) => val(row, 'z').Float),
					[0.2, 0.6]
				);
			const clips = layers().flatMap((n) => items(n, 'clip'));
			assert.equal(clips.length, 3);
			for (const [i, c] of clips.entries()) {
				const rows = children(child(fields(c), tracks));
				if (name === 'enamel')
					assert.deepEqual(
						rows.map((row) => child(row, 'amount').node_type),
						['animation_curve', 'animation_curve']
					);
				else
					assert.deepEqual(
						rows.map((row) => val(row, 'amount').Float),
						[0.25, 0.75]
					);
				assert.equal(val(child(c, 'timing'), 'start_ms').Float, [500, 1250, 1250][i]);
				assert.equal(val(child(c, 'timing'), 'length_ms').Float, 1000);
				assert(val(c, 'follow_cues').Bool);
			}
			return clips.map((c) => c.uuid);
		};
		const ids = verify();
		await intent({ kind: 'undo' });
		await refresh();
		assert.equal(layers().length, 1);
		assert.equal(layers()[0].uuid, first);
		assert.deepEqual(val(child(settings(), view), eye), start.settings[0]);
		if (name === 'enamel') assert.equal(children(child(settings(), 'tiles')).length, 1);
		await intent({ kind: 'redo' });
		await refresh();
		assert.deepEqual(verify(), ids);
		persisted.push(() => assert.deepEqual(verify(), ids));
		proof.cases.push({
			name,
			media,
			cue: cue.uuid,
			clips: ids,
			invalidRejected: true,
			staleRejected: true,
			activeGestureRejected: true,
			oneUndo: true,
			redo: true
		});
	}
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	assert.equal((await post('project-load', { path: project })).path, project);
	await refresh();
	for (const verify of persisted) verify();
	proof.reopened = true;
	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} finally {
	await native.close();
}
