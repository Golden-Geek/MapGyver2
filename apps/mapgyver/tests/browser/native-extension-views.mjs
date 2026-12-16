import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { build, preview } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { openNativeEditor } from './native-editor.mjs';

const [fixture, archive, evidence] = process.argv.slice(2);
assert(
	fixture && archive && evidence,
	'Supply the Level host, isolated-view archive and a fresh evidence directory.'
);
const directory = path.resolve(evidence);
await mkdir(directory);
let frontend, native;
try {
	native = await openNativeEditor({
		executable: path.resolve(fixture),
		launchArguments: ['--install-extension', path.resolve(archive)],
		appDataDirectory: path.join(directory, 'profile'),
		environment: {
			LOCALAPPDATA: path.join(directory, 'local'),
			GOLDEN_LEVEL_WORKBENCH_FIXTURE: '1',
			GOLDEN_EXTENSION_FIXTURE_GATE: directory
		},
		prepareFrontend: async (port) => {
			const root = path.resolve('golden/packages/golden-ui/tests/browser/fixture');
			const outDir = path.join(directory, 'frontend');
			await build({
				configFile: false,
				root,
				logLevel: 'warn',
				plugins: [svelte({ configFile: false })],
				define: { LEVEL_FIXTURE_BACKEND_PORT: JSON.stringify(port) },
				build: {
					outDir,
					emptyOutDir: false,
					rollupOptions: { input: path.join(root, 'project-provider.html') }
				}
			});
			frontend = await preview({
				configFile: false,
				root,
				logLevel: 'warn',
				build: { outDir },
				preview: { host: '127.0.0.1', port: 0, strictPort: true }
			});
			return `http://127.0.0.1:${frontend.httpServer.address().port}/project-provider.html`;
		}
	});
	const { base, page } = native;
	page.setDefaultTimeout(9000);
	const violations = [];
	page.on('console', (message) => {
		if (message.type() === 'error') console.error(message.text());
	});
	page.on('requestfailed', (request) =>
		console.error(new URL(request.url()).pathname, request.failure()?.errorText)
	);
	page.on('response', (response) => {
		if (response.status() >= 400)
			console.error(response.status(), new URL(response.url()).pathname);
	});
	page.on('pageerror', (error) => violations.push(error.message));
	let token;
	const request = (route, body) =>
		fetch(`${base}/api/ui/${route}`, {
			method: body === undefined ? 'GET' : 'POST',
			headers: {
				...(token ? { Authorization: `Bearer ${token}` } : {}),
				'content-type': 'application/json'
			},
			body: body === undefined ? undefined : JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
	const query = async (route, body) => {
		const response = await request(route, body);
		const result = await response.json();
		assert(response.ok, `${route} returned ${response.status}: ${JSON.stringify(result)}`);
		return result;
	};
	const snapshot = () => query('snapshot', { scope: 'wholeGraph' });
	const edit = async (intent) => {
		const ack = await query('intent', intent);
		assert(ack.success, JSON.stringify(ack));
	};
	assert.equal((await request('extension-views')).status, 401);
	token = (await query('session', {})).token;
	assert.deepEqual(await query('extension-views'), []);

	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	async function manager(status) {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		await button(`studio.views ${status}`).click();
	}
	await manager('Installed · Disabled');
	assert(await button('Apply').isDisabled());
	await dialog.getByRole('checkbox', { name: /project read.*meter/ }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await button('Apply').click();
	await button('studio.views Active').waitFor();
	await button('Close').click();
	const [descriptor] = await query('extension-views');
	assert.equal(descriptor.id, 'studio.views:meter');
	assert.deepEqual(descriptor.fields, ['gain']);

	const root = (await snapshot()).nodes.find((node) => node.node_type === 'level_workbench_root');
	for (const [label, gain] of [
		['Alpha', 4],
		['Beta', 7]
	]) {
		await edit({
			kind: 'createUserItem',
			parent: root.node_id,
			node_type: 'blueprint::extensions::authored::studio.views:level',
			label,
			initial_params: [{ decl_id: 'gain', value: { Float: gain } }]
		});
	}
	const graph = await snapshot();
	const [alpha, beta, wrong] = ['Alpha', 'Beta', 'Level'].map((label) =>
		graph.nodes.find((node) => node.meta.label === label)
	);
	const viewRequest = (node) => ({
		id: descriptor.id,
		generation: descriptor.generation,
		projectGeneration: String(graph.project_generation),
		target: node.uuid,
		targetNode: String(node.node_id),
		includeSource: true
	});
	const admitted = await query('extension-view', viewRequest(alpha));
	assert.deepEqual(admitted.fields, { gain: { Float: 4 } });
	assert(typeof admitted.source === 'string');
	assert.equal((await request('extension-view', viewRequest(wrong))).ok, false);
	const follow = { ...viewRequest(alpha), includeSource: false, attachment: admitted.attachment };
	assert.equal((await query('extension-view', follow)).source, undefined);
	assert.equal((await request('extension-view', { ...follow, attachment: '0' })).ok, false);

	const row = (node) => page.locator(`[data-tree-node-id="${node.node_id}"]`);
	const tab = (node) =>
		page
			.locator('[data-panel-type="extension-view"]')
			.filter({ hasText: `Level Meter · ${node.meta.label}` });
	const output = page.frameLocator('iframe[title="Level Meter"]:visible').getByRole('status');
	const show = async (node, gain) => {
		await tab(node).click();
		await output.filter({ hasText: `${node.meta.label} · Gain ${gain} · gain · worker network blocked` }).waitFor();
	};
	const open = async (node, gain) => {
		await row(node).click({ button: 'right' });
		await page.getByRole('menuitem', { name: 'Open Level Meter', exact: true }).click();
		await show(node, gain);
	};
	await open(alpha, 4);
	const isolated = await output.evaluate(async (_, host) => {
		let deniesParent = false;
		try {
			void parent.document;
		} catch {
			deniesParent = true;
		}
		const blocked = new Promise((resolve) => {
			addEventListener('securitypolicyviolation', (event) => resolve(event.violatedDirective), {
				once: true
			});
			setTimeout(() => resolve('no violation'), 1800);
		});
		void fetch(host + '/api/ui/health').catch(() => {});
		return { origin: window.origin, deniesParent, network: await blocked };
	}, base);
	assert.deepEqual(isolated, { origin: 'null', deniesParent: true, network: 'connect-src' });
	await open(beta, 7);
	await show(alpha, 4);
	assert.equal(await page.locator('[data-panel-type="extension-view"]').count(), 2);
	const gain = graph.nodes.find(
		(node) => alpha.children.includes(node.node_id) && node.decl_id === 'gain'
	);
	await edit({ kind: 'setParam', node: gain.node_id, value: { Float: 6 }, behaviour: 'Coalesce' });
	await show(alpha, 6);
	await page.screenshot({ path: path.join(directory, 'editor.png') });
	await edit({ kind: 'removeNode', node: alpha.node_id });
	await page.getByText('The editor target is unavailable or inactive.', { exact: true }).waitFor();
	assert.equal((await request('extension-view', follow)).ok, false);
	await show(beta, 7);
	await edit({ kind: 'undo' });
	await show(alpha, 6);
	assert.equal((await request('extension-view', follow)).ok, false);

	await manager('Active');
	await button('Disable').click();
	await button('studio.views Installed · Disabled').waitFor();
	assert.deepEqual(await query('extension-views'), []);
	assert.equal((await request('extension-view', follow)).ok, false);
	await button('Close').click();
	await page.locator('iframe[title="Level Meter"]').waitFor({ state: 'detached' });
	await page
		.getByText('The extension editor or its read grant is unavailable.', { exact: true })
		.first()
		.waitFor();
	await manager('Installed · Disabled');
	await button('Apply').click();
	await button('studio.views Active').waitFor();
	await button('Close').click();
	await show(alpha, 6);
	await show(beta, 7);
	const [replacement] = await query('extension-views');
	assert.notEqual(replacement.generation, descriptor.generation);
	assert.equal((await request('extension-view', follow)).ok, false);
	assert.equal(await page.locator('[data-panel-type="extension-view"]').count(), 2);
	await tab(beta).getByRole('button', { name: 'Close panel' }).click();
	await show(alpha, 6);
	await tab(alpha).getByRole('button', { name: 'Close panel' }).click();
	await page.locator('iframe[title="Level Meter"]').waitFor({ state: 'detached' });
	assert.equal((await snapshot()).history.undo_len, graph.history.undo_len + 1);
	assert.deepEqual(violations, []);
	const report = {
		isolated,
		view: descriptor.id,
		targets: [alpha.uuid, beta.uuid],
		rebound: replacement.generation
	};
	await writeFile(path.join(directory, 'verification.json'), JSON.stringify(report, null, 2));
	console.log(JSON.stringify(report));
} catch (error) {
	if (native) {
		await writeFile(
			path.join(directory, 'workbench-failure.txt'),
			await native.page.locator('body').innerText()
		);
		await native.page.screenshot({ path: path.join(directory, 'workbench-failure.png') });
	}
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		if (frontend) {
			frontend.httpServer.closeAllConnections();
			await new Promise((resolve) => frontend.httpServer.close(resolve));
		}
	}
}
