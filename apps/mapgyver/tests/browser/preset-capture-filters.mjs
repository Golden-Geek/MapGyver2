import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
let token;

async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		signal: AbortSignal.timeout(6000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const editPreset = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.presets',
			operation: 'edit',
			payload
		})
	).result.value;

try {
	token = (await post('session', {})).token;
	for (const [media_kind, label] of [
		['SolidColor', 'Preset source'],
		['ParticleSystem', 'Preset particles']
	]) {
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'CreateMedia', media_kind, label }
		});
	}
	const authored = await snapshot();
	const source = (label) =>
		authored.nodes.find((node) => node.node_type === 'mapgyver.media' && node.meta.label === label)
			.uuid;
	const groupLabel = 'Media capture filters';
	const particles = await editPreset({
		kind: 'addMember',
		source: source('Preset particles'),
		destination: { kind: 'newGroup', label: groupLabel }
	});
	const solid = await editPreset({
		kind: 'addMember',
		source: source('Preset source'),
		destination: { kind: 'existingGroup', group: particles.membership.group }
	});
	const { nodes } = await snapshot();
	const particleMember = nodes.find((node) => node.uuid === particles.membership.member);
	assert(
		nodes.some(
			(node) => particleMember.children.includes(node.node_id) && node.decl_id === 'capture_filters'
		)
	);
	const group = nodes.find((node) => node.uuid === particles.membership.group);
	const presets = nodes.find(
		(node) => group.children.includes(node.node_id) && node.decl_id === 'presets'
	);
	await intent({
		kind: 'createUserItem',
		parent: presets.node_id,
		node_type: 'preset',
		label: 'Captured scene',
		initial_params: []
	});

	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
	page.setDefaultTimeout(8000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset', exact: true }).click();
	const manager = page.locator('section[aria-label="Presets"]');
	await manager.getByRole('button', { name: 'Show members' }).click();
	await manager.getByRole('button', { name: groupLabel, exact: true }).click();
	const pane = manager.getByRole('complementary', { name: 'Members' });
	const particleRow = pane.locator(`[data-member-node="${particles.memberNode}"]`);
	const solidRow = pane.locator(`[data-member-node="${solid.memberNode}"]`);
	await particleRow.getByRole('button', { name: 'Capture Filters' }).click();
	for (const label of ['Emitters', 'Forces', 'Cameras', 'Group', 'FX', 'Channels']) {
		await particleRow.getByRole('group', { name: label, exact: true }).waitFor();
	}
	await particleRow
		.getByRole('group', { name: 'Emitters', exact: true })
		.getByRole('checkbox')
		.uncheck();
	const deadline = Date.now() + 5000;
	for (;;) {
		const filter = (await snapshot()).nodes.find((entry) => entry.decl_id === 'capture_emitters');
		if (filter?.data.param.value.Bool === false) break;
		assert(Date.now() < deadline, JSON.stringify(filter));
		await delay(40);
	}
	await solidRow.getByRole('button', { name: 'Capture Filters' }).click();
	for (const label of ['Media Parameters', 'Channels', 'FX']) {
		await solidRow.getByRole('group', { name: label, exact: true }).waitFor();
	}
	assert.equal(await solidRow.getByRole('group', { name: 'Emitters', exact: true }).count(), 0);

	await manager.getByRole('button', { name: 'Captured scene', exact: true }).click();
	await pane.getByRole('button', { name: 'Show inherited members', exact: true }).click();
	await pane.getByRole('button', { name: 'Show all group members', exact: true }).click();
	await particleRow.waitFor();
	assert.equal(await particleRow.getByRole('button', { name: 'Capture Filters' }).count(), 0);
	assert.deepEqual(errors, []);
	await writeFile(
		path.join(directory, 'proof.json'),
		JSON.stringify(
			{
				media: ['Particle System', 'Solid Color'],
				edited: 'Emitters',
				scope: 'Preset Group'
			},
			null,
			2
		)
	);
	console.log('Media capture filters passed in the Preset Group workbench.');
} catch (error) {
	throw new Error(host.log(), { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
