import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { openInstalledMedia } from './installed-media.mjs';
import { localGenerationModel } from './local-generation-model.mjs';
import {
	fixtureReply,
	manualScene,
	scorePoseSamples,
	scoreRevision,
	vaneBank
} from './previs-evaluation-scenes.mjs';

const [corpusPath, output, archive, mode, packs, ...requested] = process.argv.slice(2);
assert(
	corpusPath && output && archive && ['manual', 'fixture', 'model'].includes(mode),
	'Pass the corpus, output directory, Previs archive, manual/fixture/model, add-on directory or "-", and optional case IDs'
);
const corpusBytes = await readFile(corpusPath);
const corpus = JSON.parse(corpusBytes);
const config = corpus.settings;
const evaluationPort = Number(process.env.MAPGYVER_EVALUATION_PORT ?? config.hostPort);
assert(Number.isInteger(evaluationPort) && evaluationPort > 0 && evaluationPort <= 65535);
const cases = requested.length
	? requested.map((id) => {
			const item = corpus.cases.find((test) => test.id === id);
			assert(item, 'Unknown case ' + id);
			return item;
		})
	: corpus.cases;
assert(new Set(corpus.cases.map(({ id }) => id)).size === corpus.cases.length);
for (const test of corpus.cases) assert.match(test.id, /^[a-z0-9-]+$/);
const model =
	mode === 'fixture'
		? await localGenerationModel('fixture/previs-held-out', {
				check(payload) {
					assert.equal(
						typeof payload.messages[1].content,
						'string',
						'Fixture must remain text-only'
					);
					assert(payload.response_format.json_schema.strict);
				}
			})
		: undefined;
const packageNames = ['mechanisms', 'organic-growth', 'safe-frame', 'joint-motion', 'sections'];
const addons =
	packs && packs !== '-'
		? packageNames.map((name) => ({
				name,
				packageId: 'lab.' + name,
				archive: resolve(packs, name + '.golden-extension')
			}))
		: [];
const editor = await openInstalledMedia(
	[{ name: 'previs', archive: resolve(archive) }, ...addons],
	{ outputDirectory: output }
);
const {
	native,
	root,
	proof,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	child,
	children,
	verifyHost
} = editor;
const { page } = native;
proof.corpus = createHash('sha256').update(corpusBytes).digest('hex');
proof.baseline = corpus.baseline;
proof.mode = mode;
proof.settings = config;
proof.model = mode === 'model' ? config.model : model?.model;
if (mode === 'model') {
	proof.port = evaluationPort;
	proof.providerCost = { currency: 'USD', amount: 0, service: 'LM Studio loopback' };
}
proof.structuralFailures = [];
const save = (directory, name, data) =>
	writeFile(join(directory, name + '.json'), JSON.stringify(data, null, 2) + '\n');
const operation = (operation, payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation, payload });
const command = (name, payload) =>
	page.evaluate(
		({ name, payload }) =>
			window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|' + name, payload),
		{ name, payload }
	);

async function configureModel() {
	if (mode === 'manual') return;
	const profile = (await post('snapshot', { scope: 'wholeGraph' })).nodes.find(
		({ decl_id }) => decl_id === 'ai_providers'
	);
	await set(child(profile, 'provider'), { Enum: 'lm_studio' });
	await set(child(profile, 'max_output_tokens'), { Int: config.outputTokens });
	const local = child(profile, 'lm_studio');
	for (const [field, value] of Object.entries({
		model: { Str: proof.model },
		port: { Int: model?.port ?? evaluationPort },
		custom_sampling: { Bool: true },
		seed: { Int: config.seed },
		temperature: { Float: config.temperature },
		top_p: { Float: config.topP },
		top_k: { Int: config.topK },
		skip_reasoning: { Bool: config.skipReasoning },
		retry_invalid: { Bool: config.retryInvalid },
		timeout_seconds: { Int: config.timeoutSeconds }
	}))
		await set(child(local, field), value);
}

async function snapshotScene(media) {
	const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
	const byId = new Map(nodes.map((item) => [item.node_id, item]));
	const result = new Map();
	const visit = (item) => {
		const descendants = (item.children ?? []).map((id) => byId.get(id));
		const value = item.data.param?.value;
		result.set(item.uuid, [
			item.meta.label,
			item.meta.enabled,
			item.decl_id,
			item.node_type,
			value?.Reference ? { Reference: value.Reference.uuid } : value,
			descendants.map(({ uuid }) => uuid)
		]);
		descendants.forEach(visit);
	};
	visit(nodes.find(({ uuid }) => uuid === media));
	return [...result].sort(([a], [b]) => a.localeCompare(b));
}

async function exercise(test) {
	const directory = join(root, test.id);
	await mkdir(directory);
	await post('project-new', {});
	await refresh();
	await configureModel();
	const { media } = (
		await operation('edit', {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::studio.previs:source',
			label: test.id
		})
	).reference;
	await refresh();
	const settings = () => child(child(node(media), 'parameters'), 'extension_settings');
	const timeline = child(node(media), 'timeline');
	await operation('edit', {
		kind: 'ConfigureMediaResolution',
		media,
		size: { kind: 'Fixed', extent: { width: 640, height: 360 } }
	});
	await set(child(timeline, 'fps'), { Int: config.fps });
	await set(child(timeline, 'duration_ms'), { Float: config.durationS * 1000 });
	const generation = child(settings(), 'generation');
	await set(child(generation, 'brief'), { Str: test.brief });
	await set(child(generation, 'scope'), { Enum: test.scope ?? 'auto' });
	if (test.still) await set(child(generation, 'still'), { Bool: true });
	for (const field of ['subjects', 'parts', 'instances']) {
		const count = test.inspector?.[field];
		if (count !== undefined) await set(child(generation, field), { Int: count });
	}
	if (test.inspector?.planning)
		await set(child(generation, 'planning'), { Enum: test.inspector.planning });

	const proposal = (request) => command('media_proposal', { media, request });
	const inspect = (review) => proposal({ kind: 'inspect', review });
	const apply = (review) => proposal({ kind: 'apply', review });
	const previewManual = async (test) => {
		const { session, snapshot } = await proposal({ kind: 'begin' });
		return proposal({ kind: 'preview', session, ...manualScene(test, snapshot, config.fps) });
	};
	if (test.seedProject) {
		const seed =
			test.seedProject === 'vane-bank'
				? vaneBank()
				: corpus.cases.find(({ id }) => id === test.seedProject);
		assert(seed, 'Missing authored seed ' + test.seedProject);
		const { review } = await previewManual({ ...seed, origin: test.retainedOrigin });
		const before = await inspect(review);
		assert(before.canApply, JSON.stringify(before.diff.diagnostics));
		await apply(review);
		await refresh();
		if (test.curveMidpoint !== undefined) {
			const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
			const progress = nodes.find(({ decl_id }) => decl_id === 'progress');
			assert(progress, 'Missing progress curve in the seed');
			await intent({
				kind: 'createUserItem',
				parent: progress.node_id,
				node_type: 'animation_curve_key',
				label: 'Retained midpoint',
				initial_params: []
			});
			await refresh();
			const midpoint = children(node(progress.uuid)).find(
				({ meta }) => meta.label === 'Retained midpoint'
			);
			assert(midpoint, 'Missing authored midpoint');
			await set(child(midpoint, 'position'), { Float: 0.5 });
			await set(child(midpoint, 'value'), { Float: test.curveMidpoint });
		}
	}
	const selected = test.selection
		? children(
				children(child(settings(), 'entities')).find(({ meta }) => meta.label === 'Vane assemblies')
			)
				.filter(({ meta }) => meta.label === test.selection)
				.map(({ uuid }) => uuid)
		: [];
	if (test.selection) assert.equal(selected.length, 1, test.selection);
	const state = await snapshotScene(media);
	if (test.retainedOrigin) assert(state.some(([, [label]]) => label === 'Retained supplier'));
	if (test.curveMidpoint !== undefined)
		assert(state.some(([, [label]]) => label === 'Retained midpoint'));
	const entry = { id: test.id, feasible: !test.infeasible, attempts: [] };
	if (test.inspector) entry.inspector = test.inspector;
	const conflict = new RegExp(
		test.diagnostic ?? 'still|contradict|conflict|cannot.*rotat|incompatible',
		'i'
	);
	let reply;
	let inspected;
	let result;
	async function recordAttempt(step, run) {
		const start = performance.now();
		const attempt = { step };
		entry.attempts.push(attempt);
		try {
			reply = await run();
			if (reply.outline) {
				attempt.outline = reply.outline;
				attempt.outlineUsage = reply.usage;
				return;
			}
			inspected = await inspect(reply.review);
			const index = entry.attempts.length;
			const diagnostics = inspected.diff.diagnostics;
			attempt.usage = reply.usage;
			attempt.notice = reply.notice;
			attempt.canApply = inspected.canApply;
			attempt.issues = test.infeasible
				? !inspected.canApply &&
					diagnostics.some(({ actual, severity }) => severity === 'error' && conflict.test(actual))
					? []
					: [{ field: 'a blocking diagnostic that identifies the specified conflict' }]
				: scoreRevision(test, inspected);
			attempt.passed = !attempt.issues.length;
			attempt.codes = diagnostics.map(({ code, severity, constraint }) => ({
				code,
				severity,
				constraint
			}));
			attempt.providers = inspected.provenance.decisions ?? [];
			await save(directory, 'review-' + index, inspected);
			result = attempt;
		} catch (error) {
			attempt.error = String(error);
			attempt.passed = false;
			if (
				/extension (?:exceeded its JavaScript execution budget|behavior could not complete its JavaScript turn)/i.test(
					attempt.error
				)
			)
				throw error;
		} finally {
			attempt.milliseconds = Math.round(performance.now() - start);
			await save(directory, 'attempts', entry);
		}
	}
	if (mode === 'manual') {
		if (test.infeasible)
			return {
				...entry,
				manual: test.conflict ?? 'Contradictory stillness and motion have no authored scene'
			};
		await recordAttempt('manual', () => previewManual(test));
	} else {
		const {
			guard,
			provider,
			model: destination
		} = await operation('mediaGenerationInputs', { media });
		const captured = await command('capture_media_generation', {
			request: { media, guard, expected: [provider, destination], selected }
		});
		const generate = (parameters = {}) =>
			command('generate_media_proposal', {
				request: { media, ...captured, ...parameters }
			});
		const respond = () => {
			if (model)
				model.replyWith(({ messages }) => fixtureReply(test, JSON.parse(messages[1].content)));
		};
		respond();
		await recordAttempt('first', generate);
		if (reply?.outline) {
			const expand = reply.review;
			respond();
			await recordAttempt('expansion', () => generate({ expand }));
		}
		entry.firstPass = result?.passed ?? false;
		for (
			let index = 0;
			index < corpus.qualification.maximumRepairs && reply?.canRepair && !result?.passed;
			index++
		) {
			const repair = reply.review;
			respond();
			await recordAttempt('repair-' + (index + 1), () => generate({ repair }));
			if (entry.attempts.at(-1).error) break;
		}
	}
	entry.passed = result?.passed ?? false;
	assert.deepEqual(await snapshotScene(media), state, test.id + ' changed the scene before Apply');
	if (inspected?.canApply) {
		await apply(reply.review);
		const applied = await snapshotScene(media);
		if (test.sparse && entry.passed) {
			const beforeById = new Map(state);
			assert.equal(applied.length, state.length, 'A sparse edit retains every project node');
			const touched = applied.filter(
				([id, value]) => JSON.stringify(beforeById.get(id)) !== JSON.stringify(value)
			);
			assert.equal(touched.length, 1, 'A sparse edit changes exactly one project node');
			entry.changedNode = touched[0][0];
		}
		await intent({ kind: 'undo' });
		assert.deepEqual(await snapshotScene(media), state, test.id + ' requires more than one Undo');
		await intent({ kind: 'redo' });
		assert.deepEqual(await snapshotScene(media), applied, test.id + ' requires more than one Redo');
		entry.transaction = 'Apply, Undo and Redo matched the captured state';
		await refresh();
		const screenshotTimes =
			test.tracks?.length || test.sparse?.kind === 'endpoint' ? [0, 1000] : [0];
		const times = new Set([
			...screenshotTimes,
			...(test.poseChecks ?? []).map(({ timeMs }) => timeMs)
		]);
		entry.images = [];
		const followedViews = [];
		const frames = new Map();
		for (const time of times) {
			await set(child(timeline, 'position_ms'), { Float: time });
			const { guard, guides, graph, at } = await operation('spatialScene', {
				media: node(media).node_id
			});
			if (test.poseChecks) {
				assert(Math.abs(Number(at) - time * 1e6) <= 1, 'Expected the requested evaluated frame');
				frames.set(time, graph);
			}
			if (!screenshotTimes.includes(time)) continue;
			if (test.cameraFollow) followedViews.push({ eye: guides.eye, target: guides.target });
			const frame = await command('freeze_frame', { request: { id: randomUUID(), media, guard } });
			const name = `frame-${time}.png`;
			await writeFile(join(directory, name), Buffer.from(frame.image, 'base64'));
			entry.images.push(name);
		}
		if (test.cameraFollow) {
			entry.followedViews = followedViews;
			if (entry.passed) assert.notDeepEqual(followedViews[0], followedViews[1]);
		}
		if (test.poseChecks) {
			entry.poseChecks = scorePoseSamples(
				test.poseChecks,
				frames,
				new Map(applied.map(([id, [label]]) => [id, label]))
			);
			await save(directory, 'pose-checks', entry.poseChecks);
			if (entry.passed)
				assert.deepEqual(
					entry.poseChecks.filter(({ passed }) => !passed),
					[],
					'Evaluated pose disagrees with the verified authored scene'
				);
		}
		if (!(await post('project-save', { path: join(directory, 'scene.mapgyver') })).ok)
			throw Error('Could not save evaluation scene for ' + test.id);
	}
	return entry;
}

try {
	await session();
	await page.getByRole('button', { name: 'Open File menu' }).waitFor();
	const { status } = await page.evaluate(() =>
		window.__TAURI_INTERNALS__.invoke('manage_extensions', { request: { kind: 'status' } })
	);
	proof.active = Object.fromEntries(
		Object.entries(status.active).map(([id, value]) => [id, value.selection.digest])
	);
	assert.deepEqual(proof.active, proof.archives);
	for (const test of cases) {
		try {
			const result = await exercise(test);
			proof.cases.push(result);
			console.log(`${test.id}  first=${result.firstPass ?? '-'}  final=${result.passed ?? '-'}`);
		} catch (error) {
			proof.structuralFailures.push({ id: test.id, error: String(error) });
			console.error(test.id, error);
		}
		await save(root, 'proof', proof);
	}
	await verifyHost();
	assert.deepEqual(editor.errors, []);
	assert.deepEqual(
		proof.structuralFailures,
		[],
		'An evaluation did not complete its structural checks'
	);
} finally {
	await save(root, 'proof', proof);
	await Promise.all([native.close(), model?.close()]);
}
