// Short in-app timing and projected-center diagnostic. Pixel contribution after
// overlap and delivered frame identity require separate image checks.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { release } from 'node:os';
import { setTimeout as delay } from 'node:timers/promises';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { adapterKey, observeNativeAdapter } from './native-adapter.mjs';
import { beginAdapterTelemetry } from './particle-adapter-telemetry.mjs';
import {
	analyzePhysicalScreen, beginPhysicalScreenTrace, physicalScreenPixels, selectPhysicalScreen
} from './particle-physical-screen.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { openInitialScreenDesktop } from '../headless/initial-screen-host.mjs';
import { traceRows } from './native-particle-lifecycle.mjs';
import { analyzePassCapture, latestFullPool, latestNativeAdapter } from './particle-trace-stream.mjs';
import { pausedShadowRuns, summarize } from './particle-pass-analysis.mjs';
import { controls, populationControls } from './particle-population.mjs';
import { screenRecording, verifyRecording } from './particle-screen-recording.mjs';
import { verifyEditorCadence } from './particle-editor-cadence.mjs';
import { authorConcert, concertBlackoutRuns, concertRig } from './particle-concert.mjs';

const root = path.resolve(process.env.MAPGYVER_PASS_DIR ?? 'target/particle-pass-timing');
const app = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const helper = path.resolve(
	process.env.MAPGYVER_NATIVE_QUALIFICATION_BINARY ?? 'target/debug/native_qualification.exe'
);
const hardware = JSON.parse(
	execFileSync(helper, ['--role', 'hardware'], { windowsHide: true, encoding: 'utf8' })
);
const powerScheme = () =>
	execFileSync('powercfg', ['/GETACTIVESCHEME'], { windowsHide: true, encoding: 'utf8' }).trim();
const powerSchemeAtStart = powerScheme();
const extent = { width: 1920, height: 1080 };
const warmupMs = Number(process.env.MAPGYVER_PARTICLE_WARMUP_MS ?? 3000);
const sampleMs = Number(process.env.MAPGYVER_PARTICLE_SAMPLE_MS ?? 5000);
assert(Number.isSafeInteger(warmupMs) && warmupMs >= 0);
assert(Number.isSafeInteger(sampleMs) && sampleMs > 0);
const releaseDesktop = process.argv.includes('--release-desktop');
const physicalDisplay = process.argv.includes('--physical-screen')
	? selectPhysicalScreen(hardware, extent)
	: undefined;
if (physicalDisplay)
	assert(releaseDesktop, 'The physical Screen fixture requires the ordinary release app');
const cases = {
	starfield: { pools: 5, blend: 'Additive', size: 2 },
	dust: { pools: 5, blend: 'Alpha', size: 2 },
	spheres: { pools: 1, solid: true, size: 5 },
	cloud: { pools: 1, solid: true, cloud: true, size: 5 },
	concert: { pools: 1, solid: true, concert: true, size: 5 }
};

async function run(name) {
	const sceneCase = cases[name];
	assert(sceneCase, name);
	const { pools, blend, size, solid, cloud, concert } = sceneCase;
	const capacity = pools * 1_000_000;
	const checkPopulation = name === 'starfield' && process.argv.includes('--count-controls');
	const recordScreen = process.argv.includes('--record-screen');
	const checkCadence = name === 'starfield' && process.argv.includes('--editor-pressure');
	const directory = await mkdtemp(path.join(root, name + '-'));
	console.error(directory);
	const traces = path.join(directory, 'traces');
	const watchdogMs = Math.max(10 * 60 * 1000, warmupMs + sampleMs + 90000);
	const environment = {
		MAPGYVER_NATIVE_DIAGNOSTICS: traces,
		MAPGYVER_GPU_PASSES: '1',
		MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: physicalDisplay ? '0' : '1',
		MAPGYVER_NATIVE_DIAGNOSTICS_SUSTAINED: sampleMs > 60000 ? '1' : '0'
	};
	const native = releaseDesktop
		? await openInitialScreenDesktop(directory, { environment, watchdogMs })
		: await openNativeEditor({
			appDataDirectory: path.join(directory, 'profile'),
			temporaryRoot: directory,
			environment,
			watchdogMs
		});
	const { page } = native;
	const hostExit = new Promise((resolve) => native.app.once('exit', (code, signal) =>
		resolve({ code, signal })
	));
	async function waitForCapture(ms) {
		assert(native.app.exitCode === null && native.app.signalCode === null, 'capture host exited');
		const exited = await Promise.race([delay(ms, null, { ref: false }), hostExit]);
		assert.equal(exited, null, 'capture host exited during a timed measurement');
	}
	let token, nodes, adapter, begin, end, interrupted;
	let saved;
	let finishTelemetry, finishPhysicalTrace, physicalWindow;
	let cadence;
	let rig, liveBlackout;
	let lightMotion, heldLightMotion;
	const captureDetails = () => ({
		name,
		...sceneCase,
		begin,
		end,
		interrupted,
		adapter,
		physicalDisplay,
		physicalWindow,
		cadence,
		liveBlackout,
		...(concert ? { rig: concertRig, lightMotion, heldLightMotion } : {})
	});
	const caseFile = path.join(directory, 'case.json');
	const sender = 'MapGyver-Video-ParticlePass-' + randomUUID();
	function capture(label) {
		const target = path.join(directory, label);
		if (physicalDisplay) {
			physicalWindow = physicalScreenPixels(target, native.app.pid, physicalDisplay, physicalWindow);
			return;
		}
		const settings = { windowsHide: true, encoding: 'utf8', timeout: 15000 };
		const receipt = JSON.parse(
			execFileSync(
				helper,
				[
					'--role',
					'video-pixels',
					'--adapter',
					String(adapter.index),
					'--name',
					sender,
					'--directory',
					target
				],
				settings
			)
		);
		assert.deepEqual(receipt, { ...extent, retired: true });
	}
	async function post(route, body) {
		const response = await fetch(`${native.base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(10000)
		});
		const data = await response.json();
		assert(response.ok, JSON.stringify(data));
		return data;
	}
	async function intent(payload) {
		const ack = await post('intent', payload);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	}
	const edit = async (type, payload) =>
		(
			await intent({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.' + type,
				operation: 'edit',
				payload
			})
		).result.value;
	const refresh = async () => {
		nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	};
	const find = (uuid) => nodes.find((n) => n.uuid === uuid);
	function child(parent, key) {
		const result = particleChild(nodes, find(parent.uuid), key);
		assert(result, `missing ${key} on ${parent.node_type}`);
		return result;
	}
	const set = (parent, key, value) =>
		intent({ kind: 'setParam', node: child(parent, key).node_id, value, behaviour: 'Append' });
	const enable = (node) =>
		intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled: true } });
	const lastStep = () => latestFullPool(traces);
	try {
		token = (await post('session', {})).token;
		const { reference } = await edit('media', {
			kind: 'CreateMedia',
			media_kind: 'ParticleSystem',
			label: name
		});
		await edit('media', {
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent }
		});
		await refresh();
		const scene = child(find(reference.media), 'particle_scene');
		const particles = child(scene, 'particles');
		const emitter = child(scene, 'emitter');
		await set(particles, 'paused', { Bool: true });
		await set(child(scene, 'camera'), 'lens_type', { Enum: 'Orthographic' });
		await set(emitter, 'shape', { Enum: 'Box' });
		await refresh();
		await set(child(scene, 'camera'), 'view_height', { Float: 5.34 });
		await set(emitter, 'position', { Vec3: [0, 0.5, 0] });
		await set(emitter, 'rotation', { Vec3: [0, 0, 0] });
		await set(emitter, 'extent', { Vec3: [8.5, 4.6, 1.5] });
		await set(emitter, 'speed', { Float: 0.06 });
		await set(emitter, 'lifetime', { Float: 2 });
		await set(emitter, 'rate', { Float: capacity });
		// Sprite diameters use output pixels. Sphere radii are world-space,
		// calibrated for a 5.34 unit orthographic view at 450 px high.
		await set(particles, 'point_size', { Float: solid ? (size * 450) / extent.height : size });
		await set(particles, 'fade', { Float: cloud ? 0.4 : 0 });
		if (solid) {
			await set(particles, 'render_mode', { Enum: 'Solid Mesh' });
			await refresh();
			await enable(child(particles, 'color_override'));
			await set(particles, 'color_override', { Color: [0.08, 0.7, 1, 1] });
			await set(particles, 'cast_shadows', { Bool: true });
			const group = directChildren(nodes, find(particles.uuid)).find(
				(n) => n.decl_id === 'volumetric_light'
			);
			await enable(group);
			await refresh();
			if (cloud) await set(particles, 'particle_contribution', { Float: 0.2 });
			if (concert) {
				rig = await authorConcert({ scene, particles, child, find, refresh, set, intent, edit });
			}
			for (const x of concert ? [] : [-2, 2, 0]) {
				const item = find(scene.uuid).creatable_user_items.find((i) => i.label === 'Light');
				const { created_node } = await intent({
					kind: 'createUserItem',
					parent: scene.node_id,
					node_type: item.node_type,
					label: 'Light',
					initial_params: item.initial_params ?? []
				});
				await refresh();
				const light = find(created_node.uuid);
				if (!x) {
					await set(light, 'cast_shadows', { Bool: false });
					continue;
				}
				await set(light, 'shape', { Enum: 'Spot' });
				await refresh();
				await set(light, 'position', { Vec3: [x, 0.5, -4] });
				await set(light, 'rotation', { Vec3: [0, 15 * Math.sign(x), 0] });
				await set(light, 'cone_angle', { Float: 75 });
				await set(light, 'intensity', { Float: 12 });
			}
		} else {
			await set(particles, 'blend_mode', { Enum: blend });
			await set(emitter, 'birth_color', { Color: [0.08, 0.7, 1, 0.4] });
		}
		await set(particles, 'capacity', { Int: capacity });
		await refresh();
		assert.deepEqual(child(particles, 'capacity').data.param.value, { Int: capacity });
		const camera = child(scene, 'camera');
		assert.deepEqual(child(camera, 'lens_type').data.param.value, { Enum: 'Orthographic' });
		assert.deepEqual(child(camera, 'view_height').data.param.value, { Float: 5.34 });
		assert.deepEqual(child(particles, 'point_size').data.param.value, {
			Float: solid ? (size * 450) / extent.height : size
		});
		assert.equal(child(particles, 'size_over_life').meta.enabled, false);
		const [screen] = (await edit('screens', { kind: 'InspectManager' })).snapshot.screens;
		assert.deepEqual(screen.surfaces[0].definition.source, reference);
		await edit('screens', {
			kind: 'ConfigureScreen',
			screen: screen.id,
			definition: {
				enabled: true,
				target: physicalDisplay
					? { kind: 'Fullscreen', display: physicalDisplay.id }
					: { kind: 'Spout', sender, extent },
				frame_rate: { kind: 'Explicit', fps: 60 },
				anti_aliasing: 'Raw'
			}
		});
		const recorder = recordScreen
			? await screenRecording({ post, intent, refresh, find, set, screen, directory, extent })
			: null;
		let panel;
		if (releaseDesktop) {
			execFileSync(
				'powershell',
				[
					'-NoProfile', '-File', 'apps/mapgyver/tests/native/workbench-controls.ps1',
					'-ProcessId', String(native.app.pid), '-Controls', `Medias|${name}|Media Preview|Open Particle Editor`
				],
				{ windowsHide: true, timeout: 50000, encoding: 'utf8' }
			);
			const deadline = Date.now() + 8000;
			while (!adapter) {
				const id = await latestNativeAdapter(traces);
				if (id) {
					const key = adapterKey(id);
					const index = hardware.adapters.findIndex((entry) => adapterKey(entry.id) === key);
					assert(index >= 0);
					const gpu = hardware.adapters[index];
					assert.equal(gpu.software, false);
					adapter = { key, index, description: gpu.description };
					break;
				}
				assert(Date.now() < deadline, 'release renderer adapter not observed');
				await delay(100);
			}
		} else {
			const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp('^' + label + '$') });
			const manager = page.getByRole('region', { name: 'Medias', exact: true });
			await tab('Medias').click();
			await manager.getByRole('button', { name, exact: true }).click();
			await tab('Media Preview').click();
			await page
				.locator('[data-panel-id="media-preview"] .native-preview[data-preview-installed="true"]')
				.first()
				.waitFor({ timeout: 15000 });
			await manager
				.getByRole('button', { name: 'Open Particle Editor', exact: true })
				.click({ timeout: 10000 });
			panel = page.locator('[data-panel-id="particle-editor"]');
			await panel
				.getByLabel('Live particle simulation')
				.and(page.locator('[data-preview-installed="true"]'))
				.waitFor({ timeout: 15000 });
			adapter = await observeNativeAdapter(page, hardware);
		}
		if (checkPopulation) {
			for (const { label, capacity, rate, x = 0, alpha = 0.4 } of controls) {
				await set(emitter, 'position', { Vec3: [x, 0.5, 0] });
				await set(emitter, 'rate', { Float: rate });
				await set(emitter, 'birth_color', { Color: [0.08, 0.7, 1, alpha] });
				await set(particles, 'capacity', { Int: capacity });
				await set(particles, 'reset', { Trigger: [] });
				await delay(450);
				capture('control-' + label);
			}
			await set(emitter, 'rate', { Float: capacity });
			await set(particles, 'capacity', { Int: capacity });
		}
		if (checkCadence) {
			// Different lifetimes keep expirations distributed after missed ticks.
			const item = find(scene.uuid).creatable_user_items.find(({ label }) => label === 'Emitter');
			assert(item);
			const { created_node } = await intent({
				kind: 'createUserItem',
				parent: scene.node_id,
				node_type: item.node_type,
				label: 'Second workload emitter',
				initial_params: item.initial_params ?? []
			});
			await refresh();
			const second = find(created_node.uuid);
			await set(second, 'shape', { Enum: 'Box' });
			await refresh();
			await set(second, 'position', { Vec3: [0, 0.5, 0] });
			await set(second, 'rotation', { Vec3: [0, 0, 0] });
			await set(second, 'extent', { Vec3: [8.5, 4.6, 1.5] });
			await set(second, 'speed', { Float: 0.06 });
			await set(second, 'rate', { Float: capacity });
			await set(second, 'lifetime', { Float: 1.31 });
			await set(second, 'birth_color', { Color: [0.08, 0.7, 1, 0.4] });
		}
		await set(particles, 'reset', { Trigger: [] });
		await set(particles, 'paused', { Bool: false });
		if (checkCadence) {
			assert(panel, 'editor pressure verifies the exposed rate through the debug frontend');
			const readRate = panel.getByLabel('3D draft target frame rate', { exact: true });
			const waitForRate = (fps) =>
				readRate.filter({ hasText: new RegExp('^3D target · ' + fps + ' fps$') }).waitFor({ timeout: 16000 });
			await waitForRate(60);
			await delay(400);
			const beforeLoad = await lastStep();
			// A temporary authored size increase stresses the draw without changing the pool or the Screen.
			await set(particles, 'point_size', { Float: 16 });
			await waitForRate(30);
			const thirty = await lastStep();
			await waitForRate(20);
			const twenty = await lastStep();
			await waitForRate(15);
			const fifteen = await lastStep();
			await delay(2500);
			const loadedUntil = await lastStep();
			await set(particles, 'point_size', { Float: size });
			await waitForRate(20);
			const recovering = await lastStep();
			await delay(2700);
			const recoveringUntil = await lastStep();
			await waitForRate(30);
			const recoveringThirty = await lastStep();
			await delay(2700);
			const recoveringThirtyUntil = await lastStep();
			await waitForRate(60);
			const restored = await lastStep();
			cadence = { beforeLoad, thirty, twenty, fifteen, loadedUntil, recovering, recoveringUntil, recoveringThirty, recoveringThirtyUntil, restored };
		}
		if (physicalDisplay) {
			// Desktop pixel capture can briefly interrupt independent flip.
			// Give the live pipeline its whole warmup after that observation.
			await waitForCapture(750);
			capture('before');
		}
		await recorder?.start();
		if (physicalDisplay) {
			const monitor = adapter.index < hardware.adapters.length &&
				hardware.adapters[adapter.index].outputs.Observed?.find(({ name, attached_to_desktop }) =>
					attached_to_desktop && name === String.raw`\\.\DISPLAY${physicalDisplay.index}`
				);
			assert(monitor, 'The connected Screen must be on the active renderer adapter');
			finishPhysicalTrace = await beginPhysicalScreenTrace(
				directory, native.app.pid, Math.ceil((warmupMs + sampleMs) / 1000) + 8
			);
		}
		if (process.argv.includes('--adapter-telemetry'))
			finishTelemetry = await beginAdapterTelemetry(directory, adapter);
		await waitForCapture(warmupMs);
		if (!physicalDisplay) {
			capture('before');
			await delay(250);
		}
		begin = await lastStep();
		await writeFile(caseFile, JSON.stringify(captureDetails(), null, 2));
		let poses;
		if (rig) {
			poses = [await rig.phase()];
			await waitForCapture(sampleMs / 2);
			poses.push(await rig.phase());
			await waitForCapture(sampleMs / 2);
			poses.push(await rig.phase());
		} else {
			await waitForCapture(sampleMs);
		}
		// The live trace drains asynchronously. Leave time for the endpoint
		// after the full sustained measurement interval.
		if (sampleMs >= 600000) await delay(100);
		end = await lastStep();
		lightMotion = poses;
		// Preserve the measured interval even if a later visual checkpoint fails.
		await writeFile(caseFile, JSON.stringify(captureDetails(), null, 2));
		if (!rig && recorder) {
			// Keep the measurement endpoint inside the take while its readbacks reach the encoder.
			await delay(250);
			saved = await recorder.stop();
		}
		capture('after');
		if (rig) {
			liveBlackout = await rig.liveBlackout(capture, lastStep);
			saved = await recorder?.stop();
		}
		if (solid) {
			await set(particles, 'paused', { Bool: true });
			await rig?.holdPose();
			await delay(450);
			capture('paused');
			await delay(250);
			capture('held');
			await set(particles, 'cast_shadows', { Bool: false });
			await delay(450);
			capture('unshadowed');
			await set(particles, 'cast_shadows', { Bool: true });
			await delay(450);
			capture('restored');
			if (process.argv.includes('--repeat-shadows')) {
				// Compare repeated samples with toggles. Keep the simulation paused
				// throughout to separate refresh noise from a plan replacement.
				for (let cycle = 0; cycle < 4; cycle++) {
					await delay(250);
					capture('repeat-' + cycle);
					await set(particles, 'cast_shadows', { Bool: false });
					await delay(450);
					capture('off-' + cycle);
					await set(particles, 'cast_shadows', { Bool: true });
					await delay(450);
					capture('on-' + cycle);
				}
			}
			heldLightMotion = await rig?.pausedChecks(capture);
		}
	} catch (error) {
		if (begin && !end) {
			interrupted = { reason: error.message };
			try {
				interrupted.lastObservedStep = await lastStep();
			} catch {
				// Preserve the original failure if the live trace also became unreadable.
			}
			await writeFile(caseFile, JSON.stringify(captureDetails(), null, 2));
		}
		console.error(native.log());
		throw error;
	} finally {
		try {
			await native.close();
		} finally {
			await Promise.all([finishTelemetry?.(), finishPhysicalTrace?.(!!end)]);
		}
	}
	const details = captureDetails();
	await writeFile(caseFile, JSON.stringify(details, null, 2));
	const screens = JSON.parse(
		execFileSync('python', ['apps/mapgyver/tests/native/particle_pass_pixels.py', directory], {
			windowsHide: true,
			encoding: 'utf8'
		})
	);
	if (!concert)
		assert(
			screens.cyanPixels.every((n) => n > 1_000_000),
			JSON.stringify(screens)
		);
	assert(screens.motionPixels > 50_000, JSON.stringify(screens));
	if (solid) {
		assert(screens.brighterWithoutShadows > 10_000, JSON.stringify(screens));
	}
	const physical = physicalDisplay && analyzePhysicalScreen(directory, traces);
	const physicalScreenSerials = physical ? new Set(physical.acceptedSerials) : undefined;
	const profile = { ...details, physicalScreenSerials };
	const logs = (checkPopulation || checkCadence) && (await traceRows(traces, true));
	const { timing, after, deliveryLogs } = logs
		? { timing: summarize(logs, profile), after: logs, deliveryLogs: logs }
		: await analyzePassCapture(traces, profile, { recording: !!saved });
	const result = { ...timing, screens };
	if (physical) result.physicalScreen = physical.summary;
	if (checkPopulation) result.controls = populationControls(logs, begin, screens.controls);
	if (saved)
		result.recording = await verifyRecording(saved, extent, {
			concert,
			delivery: { logs: deliveryLogs, begin, end, physicalScreenSerials }
		});
	if (cadence) result.editorRecovery = verifyEditorCadence(logs, cadence, end);
	if (solid)
		result.paused = pausedShadowRuns(
			after,
			end,
			1 + (screens.cycles?.length ?? 0) + Number(!!concert)
		);
	if (liveBlackout) {
		const blackoutAccepted = physical && new Set(physical.blackoutAcceptedSerials);
		result.liveBlackout = concertBlackoutRuns(after, liveBlackout, blackoutAccepted);
	}
	if (concert) {
		result.lightMotion = lightMotion;
		result.heldLightMotion = heldLightMotion;
	}
	await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	return result;
}

await mkdir(root, { recursive: true });
const selected = process.argv
	.slice(2)
	.filter(
		(name) =>
			![
				'--repeat-shadows', '--count-controls', '--record-screen', '--editor-pressure',
				'--release-desktop', '--adapter-telemetry', '--physical-screen'
			].includes(name)
	);
const results = [];
for (const name of selected.length ? selected : Object.keys(cases)) results.push(await run(name));
const failures = [];
for (const result of results) {
	const { name, population, advancing, editor, recording, physicalScreen } = result;
	const capacity = cases[name].pools * 1_000_000;
	try {
		assert.deepEqual(new Set(result.extents), new Set(['main 1920x1080', 'editor 1280x720']));
		assert.equal(result.statuses.Valid, advancing, 'valid timing samples');
		assert.equal(result.fanout, advancing, 'shared Preview and Screen ticks');
		assert.equal(result.senderDiscontinuities, 0, 'Spout continuity');
		assert.equal(result.gapsBetweenAdvancingSlots, 0, 'advancing tick continuity');
		if (sampleMs >= 600000)
			assert(result.observedMs >= sampleMs, 'full sustained measurement interval');
		assert(editor * 2 >= advancing - 1, 'editor draws at least every other advancing frame');
		assert(Object.keys(result.editorGaps).every((gap) => gap === '1' || gap === '2'),
			'healthy editor cadence uses consecutive or alternate ticks');
		for (const key of ['submitted', 'live', 'inView']) {
			assert.deepEqual(population[key], { samples: advancing, min: capacity, max: capacity }, key);
		}
		assert.equal(population.editorInView.samples, editor);
		assert(
			population.births.min > 0 && population.expired.min > 0,
			'continuous renewal on every advancing tick'
		);
	} catch (error) {
		failures.push(name + ' ' + error.message);
	}
	if (physicalScreen) {
		if (physicalScreen.displayed !== advancing)
			failures.push(name + ' displayed ' + physicalScreen.displayed + ' of ' + advancing + ' advancing frames in Windows');
		if (physicalScreen.reorderedOrSimultaneous || physicalScreen.duplicateDisplays ||
			physicalScreen.displayGapsOverOneRefresh)
			failures.push(name + ' Screen irregular display cadence');
		if (!physicalScreen.presentMonLoss.no_loss_reported || physicalScreen.unmatchedRowsOnMeasuredAliases ||
			physicalScreen.unidentifiedAccepted || physicalScreen.unmatchedAccepted ||
			physicalScreen.displayTimeUnavailable || physicalScreen.dropped)
			failures.push(name + ' incomplete Windows display trace');
	}
	if (recording) {
		if (recording.delivery.shared !== advancing)
			failures.push(name + ' shared ' + recording.delivery.shared + ' of ' + advancing + ' advancing frames across all three outputs');
		if (recording.delivery.repeatedInMeasurement)
			failures.push(name + ' repeated ' + recording.delivery.repeatedInMeasurement + ' recorded frames during measurement');
		const gpu = physicalScreen?.rendererGpuWithScreenPresent;
		if (physicalScreen && gpu?.samples !== advancing)
			failures.push(name + ' incomplete GPU coverage for the displayed workload');
		const p95 = gpu?.p95_ms ?? result.timings.total.p95;
		const p99 = gpu?.p99_ms ?? result.timings.total.p99;
		if (p95 >= 15 || p99 >= 16.67)
			failures.push(name + ' GPU budget exceeded at p95 ' + p95 + ' ms and p99 ' + p99 + ' ms');
	}
}
const receipt = {
	sha256: createHash('sha256')
		.update(await readFile(app))
		.digest('hex'),
	onAC: hardware.ac_line_status,
	operatingSystemRelease: release(),
	releaseDesktop,
	powerSchemeAtStart,
	powerSchemeAtFinish: powerScheme(),
	warmupMs,
	sampleMs,
	extent,
	results,
	failures
};
await writeFile(path.join(root, 'summary.json'), JSON.stringify(receipt, null, 2) + '\n');
console.log(JSON.stringify(receipt));
// Preserve the full timing receipt even if the separate paused-image check fails.
for (const { name, screens, lightMotion, heldLightMotion } of results) {
	if (!cases[name].solid) continue;
	assert.equal(screens.heldMaxError, 0, name + ' changed while paused');
	assert.equal(screens.restoredMaxError, 0, name + ' changed after restoring shadows');
	for (const trial of screens.cycles ?? []) {
		assert.equal(trial.held, 0);
		assert.equal(trial.unshadowed, 0);
		assert.equal(trial.restored, 0);
	}
	if (cases[name].concert) {
		const images = screens.concert;
		assert.equal(images.darkLiveMax, 0);
		assert.equal(images.darkPausedMax, 0);
		assert(images.recoveredLivePixels > 50_000);
		assert.equal(images.hazeRestoredPixels, 0);
		assert.equal(images.shiftedHazeRestoredPixels, 0);
		assert.equal(images.rigRestoredPixels, 0);
		assert(images.firstShaftPixels > 10_000 && images.shiftedShaftPixels > 10_000);
		assert(images.shiftedShaftMaskPixels > 20_000);
		assert(lightMotion.every((pose) => pose.moving));
		const expected = (concertRig.speed * sampleMs) / 2000;
		for (let i = 1; i < lightMotion.length; i++) {
			const delta = lightMotion[i].offset - lightMotion[i - 1].offset - expected;
			assert(Math.abs(delta - Math.round(delta)) < 0.08, 'the show advances the Spot orbit');
		}
		assert.equal(heldLightMotion.before.moving, false);
		assert.deepEqual(heldLightMotion.blackout, heldLightMotion.before);
		assert.deepEqual(heldLightMotion.after, heldLightMotion.before);
	}
}
assert.equal(failures.length, 0, failures.join('\n'));
