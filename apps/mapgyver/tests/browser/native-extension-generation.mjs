// Build and install the rig and its independent providers with the public author toolkit.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';
import { rigModel } from './rig-model.mjs';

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
	children,
	child,
	verifyHost
} = await openInstalledMedia(
	[
		{ name: 'inspection-rig', packageId: 'lab.rig' },
		{ name: 'rig-motion', packageId: 'lab.motion-kit', dependencies: ['inspection-rig'] },
		{ name: 'rig-clearance', packageId: 'lab.sensor-clearance', dependencies: ['inspection-rig'] }
	],
	{ archiveDirectory: process.argv[3] }
);
const { page } = native;
let stage = 'create';
let model;
async function until(test) {
	const end = Date.now() + 8000;
	do {
		await refresh();
		if (await test()) return;
		await delay(80);
	} while (Date.now() < end);
	throw Error('Timed out during ' + stage);
}
try {
	await session();
	const { reference } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::lab.rig:source',
			label: 'Assembly'
		}
	});
	await refresh();
	const media = node(reference.media);
	const settings = child(child(media, 'parameters'), 'extension_settings');
	const parts = child(settings, 'parts');
	const lens = child(settings, 'lens');
	const motor = child(settings, 'motor');
	await set(child(lens, 'eye'), { Vec3: [0, 0, -5] });
	await set(child(lens, 'angle'), { Float: 45 });
	await set(child(lens, 'speed'), { Float: 2 });
	await set(child(motor, 'speed'), { Float: 3 });
	const channels = children(child(node(media.uuid), 'channels')).map(({ decl_id }) => decl_id);
	assert(channels.indexOf('view/depth') >= 0);
	assert(channels.indexOf('view/color') > channels.indexOf('view/depth'));
	for (const label of ['Hinge', 'Panel']) {
		await intent({
			kind: 'createUserItem',
			parent: parts.node_id,
			node_type: 'golden.extension.row',
			label,
			initial_params: []
		});
	}
	await refresh();
	const [pivot, panel] = children(node(parts.uuid));
	await set(child(pivot, 'position'), { Vec3: [1, 0, 0] });
	await set(child(pivot, 'scale'), { Float: 2 });
	await set(child(pivot, 'rotation'), { Vec3: [0, 0, 90] });
	await set(child(panel, 'parent'), { Reference: { uuid: pivot.uuid } });
	await set(child(panel, 'pivot'), { Vec3: [-1, 0, 0] });
	await set(child(panel, 'dimensions'), { Vec3: [2, 2, 0.1] });
	await set(child(panel, 'visible'), { Bool: true });
	await set(child(child(pivot, 'socket'), 'link'), {
		Reference: { uuid: child(panel, 'rotation').uuid }
	});
	stage = 'bind rotation track';
	const add = async (parent, node_type, label) => {
		await intent({
			kind: 'createUserItem',
			parent: parent.node_id,
			node_type,
			label,
			initial_params: []
		});
		await refresh();
		return children(node(parent.uuid)).find((n) => !parent.children?.includes(n.node_id));
	};
	const sensor = await add(node(parts.uuid), 'golden.extension.row', 'Clearance sensor');
	await set(child(sensor, 'parent'), { Reference: { uuid: panel.uuid } });
	await set(child(sensor, 'position'), { Vec3: [1.5, 0, 0] });
	const timeline = child(media, 'timeline');
	const layer = await add(timeline, 'golden.timeline.clips');
	const clip = await add(layer, 'golden.timeline.clip');
	const cue = await add(
		child(node(timeline.uuid), 'cues'),
		'golden.timeline.cue',
		'Inspection stop'
	);
	const cueFields = child(cue, 'extension_settings');
	await set(child(child(cueFields, 'focus'), 'speed'), { Float: 4 });
	await set(child(child(cueFields, 'travel'), 'speed'), { Float: 5 });
	const track = await add(
		child(child(clip, 'extension_settings'), 'tracks'),
		'golden.extension.row'
	);
	await set(child(track, 'target'), { Reference: { uuid: panel.uuid } });
	await set(child(track, 'end'), { Vec3: [0, 180, 0] });
	const copy = await add(node(parts.uuid), 'golden.extension.row', 'Spare probe');
	await set(child(copy, 'position'), { Vec3: [1, 0, 0] });
	const copyTrack = await add(
		node(child(child(clip, 'extension_settings'), 'tracks').uuid),
		'golden.extension.row',
		'Spare sweep'
	);
	await set(child(copyTrack, 'target'), { Reference: { uuid: copy.uuid } });
	await set(child(copyTrack, 'end'), { Vec3: [0, 180, 0] });
	const hingePosition = () => child(node(pivot.uuid), 'position').data.param.value.Vec3[0];
	const endAngle = () => child(node(track.uuid), 'end').data.param.value.Vec3[1];
	const mediaRow = async () => {
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		return page
			.locator(
				'section[data-panel-id="media-manager"] [data-tree-node-id="' +
					node(media.uuid).node_id +
					'"]'
			)
			.first();
	};
	stage = 'review a manual tool on the generation-enabled source';
	await (
		await mediaRow()
	)
		.getByRole('button', { name: 'Open Inspection tools', exact: true })
		.click();
	await page.getByRole('button', { name: 'Calibrate hinge', exact: true }).click();
	const manual = page.getByRole('dialog', { name: 'Calibrate hinge' });
	await manual.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.equal(hingePosition(), 1);
	assert.equal(endAngle(), 180);
	await manual.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => hingePosition() === 6 && endAngle() === 60);
	await intent({ kind: 'undo' });
	await until(() => hingePosition() === 1 && endAngle() === 180);
	proof.cases.push(stage);

	stage = 'cancel a pending reviewed generation';
	model = await rigModel();
	const preferences = await post('snapshot', { scope: 'wholeGraph' });
	const providers = preferences.nodes.find((item) => item.decl_id === 'ai_providers');
	const local = child(providers, 'lm_studio');
	await set(child(providers, 'provider'), { Enum: 'lm_studio' });
	await set(child(local, 'port'), { Int: model.port });
	await set(child(local, 'model'), { Str: model.model });
	const generation = page.getByRole('dialog', { name: /Generate.*Assembly/ });
	const addSketch = async () => {
		await generation.getByRole('button', { name: 'Add references', exact: true }).click();
		await generation.getByRole('button', { name: 'New sketch', exact: true }).click();
		await generation.getByRole('button', { name: 'Done', exact: true }).click();
	};
	const startGeneration = async ({ automatic = 0, image = false } = {}) => {
		await (await mediaRow()).getByRole('button', { name: 'Generate with AI', exact: true }).click();
		await generation.getByLabel('Auto-correct').selectOption(String(automatic));
		if (image) {
			await addSketch();
			await generation.getByRole('button', { name: 'Review & send', exact: true }).click();
			await generation.getByRole('button', { name: 'Send with 1 image', exact: true }).click();
		} else {
			await generation.getByRole('button', { name: 'Generate', exact: true }).click();
		}
	};
	model.holdNext();
	await startGeneration();
	await until(() => model.calls.length === 1);
	await generation.getByRole('button', { name: 'Cancel', exact: true }).click();
	await generation.waitFor({ state: 'hidden' });
	await until(() => model.closed === 1);
	assert.equal(hingePosition(), 1);
	assert.equal(endAngle(), 180);
	model.release();
	proof.cases.push(stage);

	stage = 'apply exactly the generated pose and track from an installed provider';
	await startGeneration();
	await generation.getByRole('list', { name: 'Proposed changes' }).waitFor();
	assert.equal(await generation.getByRole('listitem').count(), 2);
	await generation.getByText('The motion kit calibrated the angle', { exact: true }).waitFor();
	await generation.getByText('Sensor travel 2.113 m', { exact: true }).waitFor();
	await generation
		.getByText('Staged panel rotation 25.00° at the midpoint', { exact: true })
		.waitFor();
	const captured = JSON.parse(model.calls[1].messages[1].content);
	const { lensSpeed, motorSpeed, cueSpeeds, reviewView } = captured;
	assert.deepEqual(
		{ lensSpeed, motorSpeed, cueSpeeds, reviewView },
		{
			lensSpeed: 2,
			motorSpeed: 3,
			cueSpeeds: [[4, 5]],
			reviewView: 'color'
		}
	);
	proof.capture = { channels, reviewView, lensSpeed, motorSpeed, cueSpeeds };
	await generation.getByText('Source and resource estimates').click();
	await generation.getByText('lab.motion-kit:calibrated', { exact: false }).waitFor();
	await generation.getByText('lab.sensor-clearance:measure-travel', { exact: false }).waitFor();
	await generation.screenshot({ path: path.join(root, 'generation-review.png') });
	await refresh();
	assert.equal(hingePosition(), 1);
	assert.equal(endAngle(), 180);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => hingePosition() === 4 && endAngle() === 50);
	assert.equal(child(node(copy.uuid), 'position').data.param.value.Vec3[0], 1);
	assert.equal(child(node(copyTrack.uuid), 'end').data.param.value.Vec3[1], 180);
	assert.equal(child(node(sensor.uuid), 'parent').data.param.value.Reference.uuid, panel.uuid);
	assert.deepEqual(child(node(sensor.uuid), 'position').data.param.value.Vec3, [1.5, 0, 0]);
	await intent({ kind: 'undo' });
	await until(() => hingePosition() === 1 && endAngle() === 180);
	proof.cases.push(stage);

	stage = 'reject a generated review after the captured project changes';
	await startGeneration();
	await generation.getByRole('list', { name: 'Proposed changes' }).waitFor();
	await set(child(node(pivot.uuid), 'position'), { Vec3: [2, 0, 0] });
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await generation
		.getByRole('alert')
		.filter({ hasText: /changed|stale/ })
		.waitFor();
	await refresh();
	assert.equal(hingePosition(), 2);
	assert.equal(endAngle(), 180);
	proof.cases.push(stage);
	assert.equal(model.calls.length, 3);

	await generation.getByRole('button', { name: 'Close', exact: true }).click();
	const endOfRepair = (call) =>
		JSON.parse(call.messages[1].content).repair.changes.find(
			(change) => change.at.fields[0] === 'end'
		).value.value[1];
	stage = 'keep the improved draft when a second automatic repair fails';
	model.replyWith(45, 65, 'Fixture repair unavailable');
	await startGeneration({ automatic: 2, image: true });
	await generation.getByText(/Kept the previous draft/).waitFor();
	await generation.screenshot({ path: path.join(root, 'retained-repair.png') });
	assert.equal(model.calls.length, 6);
	assert.equal(model.calls[3].messages[1].content[0].type, 'image_url');
	assert.equal(endOfRepair(model.calls[4]), 50);
	assert.equal(endOfRepair(model.calls[5]), 70);
	assert.equal(JSON.parse(model.calls[4].messages[1].content).capturedAngle, 180);
	assert.equal(JSON.parse(model.calls[5].messages[1].content).capturedAngle, 180);
	assert.equal(
		JSON.parse(model.calls[4].messages[1].content).repair.diagnostics[0].constraint,
		true
	);
	assert.equal(
		JSON.parse(model.calls[5].messages[1].content).repair.diagnostics[0].code,
		'settling-margin'
	);
	await refresh();
	assert.equal(endAngle(), 180);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 70);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'reject a repair that changes the approved route before model dispatch';
	model.replyWith(85);
	await startGeneration();
	await generation.getByRole('button', { name: 'Request repair' }).click();
	await generation.getByText(/approved provider routes changed/).waitFor();
	assert.equal(model.calls.length, 7);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 90);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'cancel a repair and preserve the original reviewed draft';
	await startGeneration();
	await generation.getByRole('button', { name: 'Request repair' }).waitFor();
	model.holdNext();
	await generation.getByRole('button', { name: 'Request repair' }).click();
	await until(() => model.calls.length === 9);
	await generation.getByRole('button', { name: 'Cancel repair', exact: true }).click();
	await generation
		.getByText('Repair cancelled. Kept the previous draft.', { exact: true })
		.waitFor();
	await until(() => model.closed === 2);
	model.release();
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 50);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'send a repair image only after fresh consent';
	await startGeneration();
	await generation.getByRole('button', { name: 'Request repair' }).waitFor();
	await addSketch();
	await generation.getByRole('button', { name: 'Review images & repair', exact: true }).click();
	await generation.getByText('Review images for ' + model.model).waitFor();
	await generation.screenshot({ path: path.join(root, 'repair-image-consent.png') });
	assert.equal(model.calls.length, 10);
	model.replyWith(75);
	await generation.getByRole('button', { name: 'Send with 1 image', exact: true }).click();
	await generation.getByText('The repair improved the proposal.', { exact: true }).waitFor();
	assert.equal(model.calls.length, 11);
	const visualRepair = model.calls[10].messages[1].content;
	assert.equal(visualRepair[0].type, 'image_url');
	assert.equal(
		JSON.parse(visualRepair.at(-1).text).repair.diagnostics[0].code,
		'requested-angle-band'
	);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 80);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'repair a hard host staging failure against the same captured context';
	model.replyWith(110, 75);
	await startGeneration({ automatic: 1 });
	await generation.getByText('The repair improved the proposal.', { exact: true }).waitFor();
	assert.equal(model.calls.length, 13);
	const hardRepair = JSON.parse(model.calls[12].messages[1].content).repair.diagnostics[0];
	assert.equal(hardRepair.code, 'stage_rejected');
	assert.equal(hardRepair.severity, 'error');
	assert.match(hardRepair.actual, /out of scope/i);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 80);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'stop automatic repairs when the model repeats the proposal';
	model.replyWith(45, 45);
	await startGeneration({ automatic: 2 });
	await generation
		.getByText('The repair did not improve the proposal. Kept the previous draft.', { exact: true })
		.waitFor();
	assert.equal(model.calls.length, 15);
	assert.equal(await generation.getByRole('button', { name: 'Request repair' }).count(), 0);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 50);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push(stage);

	stage = 'block a staged hinge limit violation and repair it against the same clip';
	model.replyWith(105, 75);
	const modelCall = model.calls.length;
	await startGeneration();
	await generation
		.getByText('Staged panel rotation 55.00° at the midpoint', { exact: true })
		.waitFor();
	assert.equal(await generation.getByRole('button', { name: 'Apply changes' }).count(), 0);
	await refresh();
	assert.equal(endAngle(), 180);
	await generation.getByRole('button', { name: 'Request repair' }).click();
	await generation.getByText('The repair improved the proposal.', { exact: true }).waitFor();
	await generation
		.getByText('Staged panel rotation 40.00° at the midpoint', { exact: true })
		.waitFor();
	assert.equal(model.calls.length, modelCall + 2);
	const hingeLimit = JSON.parse(model.calls[modelCall + 1].messages[1].content).repair
		.diagnostics[0];
	assert.equal(hingeLimit.code, 'sampled-hinge-limit');
	assert.equal(hingeLimit.severity, 'error');
	assert.equal(hingeLimit.constraint, true);
	assert.equal(hingeLimit.subjects.length, 1);
	assert.equal(hingeLimit.subjectPaths, undefined);
	await generation.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => endAngle() === 80);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push({ stage, issue: hingeLimit.code, sampledBefore: 55, sampledAfter: 40 });

	stage = 'measure the linked sensor against its authored travel limit';
	await set(child(node(motor.uuid), 'clearance'), { Float: 1 });
	await startGeneration();
	await generation.getByText('Sensor travel 2.113 m', { exact: true }).waitFor();
	await generation
		.getByText('Expected 1.000 m of available sensor travel', { exact: true })
		.waitFor();
	await generation
		.getByText('Reduce the angle or move the sensor closer to the hinge.', { exact: true })
		.waitFor();
	await generation.getByText('User constraint', { exact: true }).last().waitFor();
	const measured = 2 * 2.5 * Math.sin((50 * Math.PI) / 360);
	const actual = await generation.getByText('Sensor travel 2.113 m', { exact: true }).textContent();
	const reported = Number(actual?.match(/\d+\.\d+/)?.[0]);
	assert.equal(reported, Number(measured.toFixed(3)));
	proof.measurement = {
		reportedTravelMetres: reported,
		expectedTravelMetres: measured,
		limitMetres: 1,
		angleDegrees: 50,
		leverMetres: 2.5
	};
	await generation.screenshot({ path: path.join(root, 'sensor-travel-review.png') });
	await generation.getByRole('button', { name: 'Cancel', exact: true }).click();
	await generation.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(endAngle(), 180);
	proof.cases.push(stage);

	stage = 'block a tool proposal with a scoped clearance error';
	await (
		await mediaRow()
	)
		.getByRole('button', { name: 'Open Inspection tools', exact: true })
		.click();
	await page.getByRole('button', { name: 'Check clearance', exact: true }).click();
	const clearance = page.getByRole('dialog', { name: 'Check clearance' });
	await clearance.getByText('Hinge clearance is 0.02 m', { exact: true }).waitFor();
	await clearance.getByText('Move the spare probe outward.', { exact: true }).waitFor();
	await clearance.getByText(/extension:lab.rig · hinge-clearance/).waitFor();
	assert(await clearance.getByRole('button', { name: 'Apply changes' }).isDisabled());
	await clearance.screenshot({ path: path.join(root, 'clearance-review.png') });
	await clearance.getByRole('button', { name: 'Discard' }).click();
	await clearance.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(node(panel.uuid).meta.label, 'Panel');
	proof.cases.push(stage);

	stage = 'block removal of two probes while their tracks still reference them';
	const reserve = await add(node(parts.uuid), 'golden.extension.row', 'Reserve probe');
	const secondTrack = await add(
		node(child(child(clip, 'extension_settings'), 'tracks').uuid),
		'golden.extension.row',
		'Reserve sweep'
	);
	await set(child(secondTrack, 'target'), { Reference: { uuid: reserve.uuid } });
	const runTool = async (name) => {
		const tool = page.getByRole('button', { name, exact: true });
		if (!(await tool.isVisible())) {
			await (
				await mediaRow()
			)
				.getByRole('button', { name: 'Open Inspection tools', exact: true })
				.click();
		}
		await tool.click();
	};
	await runTool('Retire probes');
	const blocked = page.getByRole('dialog', { name: 'Retire probes' });
	for (const label of ['Spare sweep', 'Reserve sweep']) {
		await blocked.getByText(label + ' references a removed target', { exact: true }).waitFor();
	}
	assert.equal(await blocked.getByText(/mapgyver.timeline · track_target_removed/).count(), 2);
	assert(await blocked.getByRole('button', { name: 'Apply changes' }).isDisabled());
	await blocked.screenshot({ path: path.join(root, 'track-conflict-review.png') });
	await blocked.getByRole('button', { name: 'Discard' }).click();
	await blocked.waitFor({ state: 'hidden' });
	await refresh();
	assert(node(copy.uuid) && node(reserve.uuid) && node(copyTrack.uuid) && node(secondTrack.uuid));
	proof.cases.push(stage);

	stage = 'review rename, replacement, local override and every removed track';
	await runTool('Review refit');
	const refit = page.getByRole('dialog', { name: 'Review refit' });
	await refit.getByText('Panel → Sight panel', { exact: true }).waitFor();
	assert.equal(await refit.getByText('Track removed', { exact: true }).count(), 2);
	for (const label of ['Spare sweep', 'Reserve sweep']) {
		await refit
			.getByRole('listitem')
			.filter({ hasText: label })
			.getByText('Track removed', { exact: true })
			.waitFor();
	}
	const probes = refit
		.getByRole('listitem')
		.filter({ has: page.getByText('Spare probe', { exact: true }) });
	assert.equal(await probes.count(), 2);
	await probes.getByText('Added', { exact: true }).waitFor();
	await probes.getByText('Removed', { exact: true }).waitFor();
	await refit
		.getByRole('list', { name: 'Replacements' })
		.getByText('Replaced', { exact: true })
		.waitFor();
	await refit
		.getByRole('list', { name: 'Override decisions' })
		.getByText('Keep local', { exact: true })
		.waitFor();
	await refit.getByText('Source and resource estimates').click();
	await refit.getByText('Sampled geometry').waitFor();
	await refit.screenshot({ path: path.join(root, 'refit-review.png') });
	await refresh();
	assert.equal(node(panel.uuid).meta.label, 'Panel');
	assert(node(copyTrack.uuid) && node(secondTrack.uuid));
	await refit.getByRole('button', { name: 'Apply changes' }).click();
	await until(
		() =>
			node(panel.uuid).meta.label === 'Sight panel' &&
			!node(copyTrack.uuid) &&
			!node(secondTrack.uuid)
	);
	assert.equal(child(node(track.uuid), 'target').data.param.value.Reference.uuid, panel.uuid);
	assert(!node(copy.uuid) && !node(reserve.uuid));
	assert(
		children(node(parts.uuid)).some(
			(item) => item.meta.label === 'Spare probe' && item.uuid !== copy.uuid
		)
	);
	await intent({ kind: 'undo' });
	await until(
		() => node(panel.uuid).meta.label === 'Panel' && node(copyTrack.uuid) && node(secondTrack.uuid)
	);
	proof.cases.push(stage);

	const proposal = (command, payload) =>
		page.evaluate(
			({ command, payload }) =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|' + command, payload),
			{ command, payload }
		);
	const request = (body) => proposal('media_proposal', { media: media.uuid, request: body });
	const run = (body) =>
		proposal('generate_media_proposal', { request: { media: media.uuid, ...body } });
	const inspect = (review) => request({ kind: 'inspect', review });
	const apply = (review) => request({ kind: 'apply', review });
	const capture = async () => {
		const { guard, provider, model } = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'mediaGenerationInputs',
			payload: { media: media.uuid }
		});
		return proposal('capture_media_generation', {
			request: { media: media.uuid, guard, expected: [provider, model], selected: [] }
		});
	};
	const previousImage = model.calls[3].messages[1].content[0].image_url.url;
	assert.match(previousImage, /^data:image\//);
	const rejectUnapprovedImage = async (reviewSession, review) => {
		const sent = model.calls.length;
		await assert.rejects(
			run({
				...reviewSession,
				repair: review,
				images: [previousImage],
				references: [{ caption: 'An earlier approved sketch' }]
			}),
			/Invalid reference images/
		);
		assert.equal(model.calls.length, sent);
	};

	stage = 'reject unconsented images without spending the repair or changing the review';
	let reviewSession = await capture();
	model.replyWith(45);
	let reviewed = await run(reviewSession);
	const beforeRejectedRepair = await inspect(reviewed.review);
	assert.equal(beforeRejectedRepair.canApply, true);
	assert.equal(reviewed.canRepair, true);
	let callCount = model.calls.length;
	await rejectUnapprovedImage(reviewSession, reviewed.review);
	assert.deepEqual(await inspect(reviewed.review), beforeRejectedRepair);
	model.replyWith(110);
	let repaired = await run({ ...reviewSession, repair: reviewed.review });
	assert.equal(repaired.review, reviewed.review);
	assert.match(repaired.notice, /did not improve/);
	assert.equal(typeof model.calls[callCount].messages[1].content, 'string');
	assert.equal(model.calls.length, callCount + 1);
	assert.deepEqual(await inspect(repaired.review), beforeRejectedRepair);
	await apply(repaired.review);
	await until(() => endAngle() === 50);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push({ stage, originalAngle: 50, deniedImageCalls: 0 });

	stage = 'enforce the repair limit after two improvements';
	reviewSession = await capture();
	model.replyWith(45, 60, 65);
	reviewed = await run(reviewSession);
	await inspect(reviewed.review);
	repaired = await run({ ...reviewSession, repair: reviewed.review });
	assert.match(repaired.notice, /improved/);
	const firstMargin = (await inspect(repaired.review)).diff.diagnostics.find(
		({ code }) => code === 'settling-margin'
	);
	assert.equal(repaired.canRepair, true);
	await rejectUnapprovedImage(reviewSession, repaired.review);
	repaired = await run({ ...reviewSession, repair: repaired.review });
	assert.match(repaired.notice, /improved/);
	const secondMargin = (await inspect(repaired.review)).diff.diagnostics.find(
		({ code }) => code === 'settling-margin'
	);
	assert.equal(firstMargin.time.lengthNs, '240000000');
	assert.equal(secondMargin.time.lengthNs, '40000000');
	assert.equal(repaired.canRepair, false);
	callCount = model.calls.length;
	await assert.rejects(
		run({ ...reviewSession, repair: repaired.review }),
		/unavailable for repair/
	);
	assert.equal(model.calls.length, callCount);
	await apply(repaired.review);
	await until(() => endAngle() === 70);
	await intent({ kind: 'undo' });
	await until(() => endAngle() === 180);
	proof.cases.push({
		stage,
		firstWarningNs: firstMargin.time.lengthNs,
		secondWarningNs: secondMargin.time.lengthNs
	});

	stage = 'reject a staged proposal after the model or an installed provider changes';
	reviewSession = await capture();
	reviewed = await run(reviewSession);
	await inspect(reviewed.review);
	await set(child(node(local.uuid), 'model'), { Str: model.model + '-different' });
	await assert.rejects(apply(reviewed.review), /changed|stale|current/i);
	await refresh();
	assert.equal(endAngle(), 180);
	await set(child(node(local.uuid), 'model'), { Str: model.model });
	reviewSession = await capture();
	reviewed = await run(reviewSession);
	const beforeDisable = await inspect(reviewed.review);
	assert(
		beforeDisable.provenance.decisions.some(
			({ key }) => key.implementation === 'lab.motion-kit:calibrated'
		)
	);
	const manage = (request) =>
		page.evaluate(
			(request) => window.__TAURI_INTERNALS__.invoke('manage_extensions', { request }),
			request
		);
	const disabled = await manage({ kind: 'disable', package: 'lab.motion-kit' });
	assert.equal(disabled.kind, 'plan');
	const committed = await manage({
		kind: 'commitPlan',
		plan: disabled.review.plan,
		approvals: [],
		native: []
	});
	assert.equal(committed.kind, 'status');
	assert(committed.status.active['lab.rig']);
	assert(!committed.status.active['lab.motion-kit']);
	await assert.rejects(apply(reviewed.review), /changed|stale|current|unavailable/i);
	await refresh();
	assert.equal(endAngle(), 180);
	proof.cases.push({ stage, destinationChanged: true, disabledPackage: 'lab.motion-kit' });

	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (e) {
	await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		path.join(root, 'failure.log'),
		stage + '\n' + errors.join('\n') + '\n' + native.log()
	);
	throw Error(stage, { cause: e });
} finally {
	await Promise.all([native.close(), model?.close()]);
}
