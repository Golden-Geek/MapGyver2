import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFile, cp, mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

export async function openInstalledMedia(
	cases,
	{
		linkedAccount = false,
		archiveDirectory,
		installedProfile,
		outputDirectory = process.argv[2]
	} = {}
) {
	assert(outputDirectory, 'Supply a fresh evidence directory');
	const root = path.resolve(outputDirectory);
	await mkdir(root);
	const profile = path.join(root, 'profile');
	if (installedProfile) {
		await cp(installedProfile, path.join(profile, 'MapGyver', 'extensions'), { recursive: true });
	}
	// Only explicitly opted-in account tests can use the installed account store.
	const environment = linkedAccount
		? { WEBVIEW2_USER_DATA_FOLDER: path.join(root, 'webview') }
		: { LOCALAPPDATA: path.join(root, 'local') };
	const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
	const run = promisify(execFile);
	const sdk = path.join(root, 'host.json');
	const digest = async (file) =>
		createHash('sha256')
			.update(await readFile(file))
			.digest('hex');
	const proof = {
		platform: process.platform,
		arch: process.arch,
		host: await digest(executable),
		archives: {},
		cases: []
	};
	await run(executable, ['--export-extension-host', sdk], {
		windowsHide: true,
		env: { ...process.env, ...environment, APPDATA: profile }
	});
	const launchArguments = [];
	for (const {
		name,
		packageId = 'studio.' + name,
		archive: prebuilt,
		dependencies = [],
		directory = 'apps/mapgyver/tests/fixtures/extensions/' + name
	} of cases) {
		const archive = path.join(root, name + '.golden-extension');
		if (prebuilt || archiveDirectory) {
			// Exercise the shipped package bytes with the installed host.
			await copyFile(prebuilt ?? path.join(archiveDirectory, name + '.golden-extension'), archive);
		} else {
			await run(
				process.execPath,
				[
					'golden/packages/golden-extension-tool/cli.mjs',
					'pack',
					directory,
					'--host',
					sdk,
					...dependencies.flatMap((name) => [
						'--dependency',
						path.join(root, name + '.golden-extension')
					]),
					'--out',
					archive,
					'--json'
				],
				{
					windowsHide: true,
					env: {
						...process.env,
						GOLDEN_EXTENSION_ARCHIVE:
							process.env.GOLDEN_EXTENSION_ARCHIVE ??
							path.resolve('golden/target/debug/golden_extension_archive.exe')
					}
				}
			);
		}
		proof.archives[packageId] = await digest(archive);
		launchArguments.push('--install-extension', archive);
	}

	const native = await openNativeEditor({
		executable,
		environment,
		appDataDirectory: profile,
		launchArguments
	});
	const { page, base } = native;
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(error.message));
	try {
		// WebView2 can expose its initial document before navigation to the workbench.
		await page
			.locator('.gc-dv-tab[data-content-panel-id="media-manager"]')
			.waitFor({ state: 'attached' });
	} catch (error) {
		await native.close();
		throw error;
	}
	let token;
	async function post(route, body) {
		const response = await fetch(base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(10000)
		});
		const value = await response.json();
		assert(response.ok, JSON.stringify(value));
		return value;
	}
	const intent = async (body) => {
		const ack = await post('intent', body);
		assert(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	};
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	let graph;
	async function refresh() {
		graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	}
	const node = (uuid) => graph.find((n) => n.uuid === uuid);
	const children = (parent) =>
		(parent.children ?? []).map((id) => graph.find((n) => n.node_id === id));
	const child = (parent, name) => children(parent).find((n) => n.decl_id === name);

	async function session() {
		token = (await post('session', {})).token;
		return token;
	}
	const verifyHost = async () => assert.equal(proof.host, await digest(executable));
	return {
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
	};
}
