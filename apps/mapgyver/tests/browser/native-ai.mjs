// Usage: node apps/mapgyver/tests/browser/native-ai.mjs <fresh directory> [installed LM Studio model key]
// A new test profile keeps the user's provider selection and project intact.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

const [destination, liveKey] = process.argv.slice(2);
assert(destination, 'Supply a fresh evidence directory.');
const root = path.resolve(destination);
await mkdir(root);
const profile = path.join(root, 'profile');
const environment = { LOCALAPPDATA: path.join(root, 'local') };
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const run = promisify(execFile);
const sdk = path.join(root, 'host.json');
await run(executable, ['--export-extension-host', sdk], {
	windowsHide: true,
	env: { ...process.env, ...environment, APPDATA: profile }
});
const cases = [
	{ name: 'swatch', input: '#FF0000', expected: 'red=255' },
	{ name: 'word-count', input: 'apple', expected: 'singular' }
];
const launchArguments = [];
const digest = async (file) =>
	createHash('sha256')
		.update(await readFile(file))
		.digest('hex');
const archives = {};
for (const { name } of cases) {
	const archive = path.join(root, name + '.golden-extension');
	await run(
		process.execPath,
		[
			'golden/packages/golden-extension-tool/cli.mjs',
			'pack',
			'apps/mapgyver/tests/fixtures/extensions/' + name,
			'--host',
			sdk,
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
	launchArguments.push('--install-extension', archive);
	archives['studio.' + name] = await digest(archive);
}

const model = liveKey || 'fixture/small';
const calls = [];
const counts = Array.from({ length: 8192 }, (_, i) => i % 65);
const twoRows = 'apple\npear and plum';
const surplusRows = 'blue\nred and orange';
let installed = true;
const server = createServer(async (req, res) => {
	res.setHeader('content-type', 'application/json');
	if (req.url === '/api/v1/models' && req.method === 'GET') {
		if (!installed) {
			return res.end(JSON.stringify({ models: [{ type: 'embedding', key: 'fixture/embed' }] }));
		}
		return res.end(
			JSON.stringify({
				models: [
					{ type: 'embedding', key: 'fixture/embed' },
					{ type: 'llm', key: 'fixture/text' },
					{
						type: 'llm',
						key: model,
						capabilities: { vision: true, reasoning: { allowed_options: ['on', 'off'] } },
						loaded_instances: [{ id: model }]
					}
				]
			})
		);
	}
	assert.equal(req.method, 'POST');
	assert.equal(req.url, '/v1/chat/completions');
	assert(!req.headers.authorization);
	let raw = '';
	for await (const chunk of req) raw += chunk;
	const payload = JSON.parse(raw);
	calls.push(payload);
	assert.equal(payload.model, model);
	assert.equal(payload.reasoning_effort, 'none');
	assert.equal(payload.temperature, 0.3);
	assert.equal(payload.top_p, 0.87);
	assert.equal(payload.top_k, 24);
	assert.equal(payload.seed, 42);
	assert.equal(payload.messages.length, 2);
	const retry = payload.messages[0].content.includes('The previous');
	const input = payload.messages[1].content;
	if (input === 'wait') return;
	let output = input === '#FF0000' ? { red: 255 } : { words: 1 };
	if (input === 'batch') output = { counts };
	if (input === 'over-limit') output = { counts: [...counts, 1] };
	if (input === twoRows || input === surplusRows) {
		assert.equal(payload.response_format.json_schema.schema.properties.counts.maxItems, 2);
		output = { counts: input === twoRows ? [1, 3] : [1, 3, 0] };
	}
	if (input === 'invalid' || (input === 'recover' && !retry)) output = { words: 99 };
	if (Array.isArray(input)) {
		assert.equal(input.length, 2);
		assert.match(input[0].image_url.url, /^data:image\/jpeg;base64,\/9j/);
		assert(['Classify this image.', 'truncated image'].includes(input[1].text));
		output = { red: 0 };
	}
	assert.deepEqual(payload.response_format.json_schema.schema.required, Object.keys(output));
	res.end(
		JSON.stringify({
			choices: [
				{
					finish_reason:
						(!retry && input === 'truncate') || input?.[1]?.text === 'truncated image'
							? 'length'
							: 'stop',
					message: { content: JSON.stringify(output), refusal: input === 'refuse' ? 'no' : null }
				}
			],
			usage: { prompt_tokens: 32, completion_tokens: 5 }
		})
	);
});
if (!liveKey) {
	server.listen(0, '127.0.0.1');
	await once(server, 'listening');
}

const evidence = {
	host: await digest(executable),
	archives,
	model,
	live: !!liveKey,
	results: []
};
let native;
async function check(reopen) {
	native = await openNativeEditor({
		executable,
		environment,
		appDataDirectory: profile,
		launchArguments: reopen ? [] : launchArguments
	});
	const { page, base } = native;
	page.setDefaultTimeout(10000);
	const invoke = (command, args) =>
		page.evaluate(
			([name, params]) => window.__TAURI_INTERNALS__.invoke(name, params),
			[command, args]
		);
	let token;
	const query = async (route, body) => {
		const response = await fetch(base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, await response.clone().text());
		return response.json();
	};
	token = (await query('session', {})).token;
	const snapshot = () => query('snapshot', { scope: 'wholeGraph' });
	const graph = await snapshot();
	const child = (owner, id) =>
		graph.nodes.find((n) => owner.children.includes(n.node_id) && n.decl_id === id);
	const providers = graph.nodes.find((n) => n.decl_id === 'ai_providers');
	assert.equal(child(providers, 'provider').data.param.value.Enum, 'lm_studio');
	const local = child(providers, 'lm_studio');
	const skip = child(local, 'skip_reasoning');
	const configured = [
		[local, 'custom_sampling', { Bool: true }],
		[local, 'temperature', { Float: 0.3 }],
		[local, 'top_p', { Float: 0.87 }],
		[local, 'top_k', { Int: 24 }],
		[local, 'seed', { Int: 42 }],
		[local, 'timeout_seconds', { Int: 270 }],
		[child(providers, 'chatgpt'), 'reasoning_effort', { Enum: 'high' }]
	];
	const write = async (node, value) =>
		assert(
			(await query('intent', { kind: 'setParam', node: node.node_id, value, behaviour: 'Append' }))
				.success
		);
	assert.deepEqual(child(local, 'retry_invalid').data.param.value, { Bool: true });
	for (const [parent, key, value] of configured) {
		const param = child(parent, key);
		if (reopen) assert.deepEqual(param.data.param.value, value);
		else {
			if (key === 'reasoning_effort') assert.equal(param.data.param.value.Enum, 'default');
			if (key === 'custom_sampling') assert.equal(param.data.param.value.Bool, false);
			await write(param, value);
		}
	}
	if (reopen) evidence.providerSettingsPersisted = true;
	assert.equal(skip.data.param.value.Bool, reopen);
	if (!liveKey && !reopen) {
		const ack = await query('intent', {
			kind: 'setParam',
			node: child(local, 'port').node_id,
			value: { Int: server.address().port },
			behaviour: 'Append'
		});
		assert(ack.success, JSON.stringify(ack));
	}
	await page.getByRole('banner').getByRole('button', { name: 'Preferences', exact: true }).click();
	for (const label of ['AI Providers', 'LM Studio']) {
		const title = page.locator('.node-title').filter({ hasText: label });
		if ((await title.getAttribute('aria-checked')) === 'false') await title.click();
	}
	const picker = page.getByRole('combobox', { name: 'LM Studio model' });
	await picker.waitFor();
	if (!reopen) {
		const temperature = page.getByText('Temperature', { exact: true }).first();
		await temperature.waitFor();
		await write(child(local, 'custom_sampling'), { Bool: false });
		await temperature.waitFor({ state: 'hidden' });
		await write(child(local, 'custom_sampling'), { Bool: true });
		await temperature.waitFor();
		evidence.samplingVisibility = true;
	}
	await picker.scrollIntoViewIfNeeded();
	await page
		.locator('.connection [role="alert"]')
		.or(picker.locator('option:not(:disabled)'))
		.first()
		.waitFor({ state: 'attached' });
	const issue = await page.locator('.connection [role="alert"]').allTextContents();
	assert.deepEqual(issue, []);
	const option = picker.locator('option').filter({ hasText: /./ });
	await page.waitForFunction(
		(key) =>
			Array.from(document.querySelectorAll('select[aria-label="LM Studio model"] option')).some(
				(item) => item.value === key
			),
		model
	);
	if (!liveKey) {
		assert(!(await option.allTextContents()).some((name) => name.includes('embed')));
		if (!reopen)
			assert(
				(await option.allTextContents()).some(
					(name) => name.includes('Vision') && name.includes('Loaded')
				)
			);
	}
	if (reopen) {
		evidence.skipReasoningPersisted = true;
		assert.equal(await picker.inputValue(), model);
		assert.deepEqual(child(local, 'model').data.param.value, { Str: model });
		evidence.persisted = true;
		return;
	}
	const keys = await picker
		.locator('option:not(:disabled)')
		.evaluateAll((items) => items.map((item) => item.value));
	if (liveKey) {
		const discovered = await invoke('lm_studio_models', { port: 1234 });
		assert.deepEqual(
			keys,
			discovered.map((item) => item.key)
		);
		evidence.available = keys;
	}
	const other = keys.find((key) => key !== model);
	if (other) {
		await picker.selectOption(other);
		assert.equal(await picker.inputValue(), other);
		if (!liveKey) await page.getByText(/Skip Reasoning has no effect/).waitFor();
		evidence.switched = true;
	}
	await picker.selectOption(model);
	await page.getByRole('button', { name: 'Refresh', exact: true }).click();
	await page.waitForFunction(
		(key) => document.querySelector('select[aria-label="LM Studio model"]:enabled')?.value === key,
		model
	);
	const connection = page.locator('.connection').filter({ has: picker });
	if (!liveKey) await connection.getByText(/Skip Reasoning can save tokens/).waitFor();
	assert(
		(
			await query('intent', {
				kind: 'setParam',
				node: skip.node_id,
				value: { Bool: true },
				behaviour: 'Append'
			})
		).success
	);
	evidence.skipReasoning = true;
	const vision = (await connection.locator('.capabilities').innerText()).includes('Vision');
	assert(await connection.evaluate((element) => element.scrollWidth <= element.clientWidth));
	evidence.vision = vision;
	evidence.pickerFits = true;
	await page.screenshot({ path: path.join(root, 'preferences.png') });
	// No sign-in or cloud request. This profile starts with no account registrations.
	const chat = page.locator('.node-title').filter({ hasText: 'ChatGPT' });
	if ((await chat.getAttribute('aria-checked')) === 'false') await chat.press('Enter');
	const connect = page.getByRole('button', { name: 'Continue with ChatGPT', exact: true });
	await connect.waitFor();
	await page.getByText('Reasoning Effort', { exact: true }).first().waitFor();
	await page.waitForFunction(() =>
		Array.from(document.querySelectorAll('button')).some(
			(button) => button.textContent.trim() === 'Continue with ChatGPT' && !button.disabled
		)
	);
	assert.deepEqual(await invoke('chatgpt_account', { request: { action: 'status' } }), {
		accounts: [],
		active: null,
		models: [],
		welcome: false,
		warning: null
	});
	evidence.signedOut = true;
	const { status } = await invoke('manage_extensions', { request: { kind: 'status' } });
	for (const { name, input, expected } of cases) {
		const owner = 'studio.' + name;
		const active = status.active[owner];
		assert(active, JSON.stringify(status.diagnostics));
		assert.equal(active.selection.digest, archives[owner]);
		const request = {
			id: randomUUID(),
			selection: active.selection,
			generation: active.generation,
			project: String(graph.project_generation),
			service: owner + '.create@1',
			input,
			images: []
		};
		const generate = (overrides = {}) =>
			invoke('generate_ai', { request: { ...request, ...overrides } });
		await assert.rejects(
			generate({ project: String(graph.project_generation + 1) }),
			/project changed/i
		);
		evidence.staleProjectRejected = true;
		if (!liveKey && name === 'swatch') {
			installed = false;
			const refresh = page.getByRole('button', { name: 'Refresh', exact: true });
			await refresh.click();
			await page.getByText(/No language models found/).waitFor();
			assert(await picker.isDisabled());
			await assert.rejects(generate({ id: randomUUID() }), /available language model/i);
			assert.equal(calls.length, 0);
			installed = true;
			await refresh.click();
			await page.waitForFunction(
				(key) =>
					document.querySelector('select[aria-label="LM Studio model"]:enabled')?.value === key,
				model
			);
			evidence.discoveryRecovered = true;
		}
		const result = await generate();
		assert.equal(result.output, expected);
		assert(result.usage.inputTokens > 0 && result.usage.outputTokens > 0);
		evidence.results.push({ owner, ...result });
		if (name === 'swatch' && vision) {
			// Only the synthetic color patch is shared. Never use a desktop screenshot as a model input.
			evidence.review = [];
			for (const color of liveKey ? ['#0000ff', '#ff0000'] : ['#0000ff']) {
				const patch = await page.evaluate((fill) => {
					const canvas = document.createElement('canvas');
					canvas.width = canvas.height = 256;
					const context = canvas.getContext('2d');
					context.fillStyle = fill;
					context.fillRect(0, 0, canvas.width, canvas.height);
					return canvas.toDataURL('image/jpeg').split(',')[1];
				}, color);
				const reviewed = await generate({
					id: randomUUID(),
					input: 'Classify this image.',
					images: [patch]
				});
				assert.equal(reviewed.output, color === '#0000ff' ? 'red=0' : 'red=255');
				evidence.review.push({ color, ...reviewed });
				if (!liveKey) {
					const before = calls.length;
					await assert.rejects(
						generate({ id: randomUUID(), input: 'truncated image', images: [patch] })
					);
					assert.equal(calls.length, before + 1);
					evidence.noImageRetry = true;
				}
			}
		}
		if (!liveKey && name === 'word-count') {
			assert.equal(calls.length, 4);
			const batch = (input) => generate({ id: randomUUID(), service: owner + '.batch@1', input });
			const large = await batch('batch');
			assert.deepEqual(large.output, counts);
			assert.equal(calls.length, 5);
			await assert.rejects(batch('over-limit'));
			assert.equal(calls.length, 7);
			evidence.largeBatch = {
				replyValues: counts.length + 2,
				replyBytes: Buffer.byteLength(JSON.stringify({ counts })),
				outputValues: counts.length + 1,
				outputBytes: Buffer.byteLength(JSON.stringify(counts)),
				verifiedEveryCount: true,
				extraItemRejected: true
			};
			assert.deepEqual((await batch(twoRows)).output, [1, 3]);
			await assert.rejects(batch(surplusRows), /list length|outside|bounds/i);
			evidence.scopedBatch = { counts: [1, 3], extraItemRejected: true };
			evidence.recovery = {};
			for (const input of ['truncate', 'recover']) {
				const before = calls.length;
				const reply = await generate({ id: randomUUID(), input });
				assert.equal(reply.output, 'singular');
				assert.equal(calls.length, before + 2);
				assert.deepEqual(reply.usage, { inputTokens: 64, outputTokens: 10 });
				evidence.recovery[input] = reply;
			}
			for (const [input, count, retry] of [
				['invalid', 2, true],
				['refuse', 1, true],
				['invalid', 1, false]
			]) {
				const before = calls.length;
				await write(child(local, 'retry_invalid'), { Bool: retry });
				await assert.rejects(generate({ id: randomUUID(), input }));
				assert.equal(calls.length, before + count);
			}
			await write(child(local, 'retry_invalid'), { Bool: true });
			const requestsBeforeCancel = calls.length;
			evidence.invalidRejected = true;
			for (const action of ['cancel', 'revoke']) {
				const id = randomUUID();
				const before = calls.length;
				const rejected = assert.rejects(
					generate({ id, input: 'wait' }),
					action === 'cancel' ? /cancelled/i : /stale|generation|active|changed|retired/i
				);
				for (let n = 0; n < 100 && calls.length === before; n++) await delay(50);
				assert.equal(calls.length, before + 1);
				if (action === 'cancel') {
					assert.equal(await invoke('cancel_ai', { id }), true);
				} else {
					await invoke('manage_extensions', {
						request: {
							kind: 'revoke',
							selection: active.selection,
							permission: { kind: 'aiGeneration', scope: 'create' }
						}
					});
				}
				await rejected;
				evidence[action] = true;
			}
			await assert.rejects(generate({ id: randomUUID() }));
			assert.equal(calls.length, requestsBeforeCancel + 2);
			// A pending request from an unrelated, still-approved extension must also
			// be invalidated if the user replaces the project during inference.
			const registry = await invoke('manage_extensions', { request: { kind: 'status' } });
			const swatch = registry.status.active['studio.swatch'];
			const replaced = assert.rejects(
				generate({
					id: randomUUID(),
					service: 'studio.swatch.create@1',
					input: 'wait',
					selection: swatch.selection,
					generation: swatch.generation
				}),
				/project changed|stale|generation/i
			);
			for (let n = 0; n < 100 && calls.length === requestsBeforeCancel + 2; n++) await delay(50);
			assert.equal(calls.length, requestsBeforeCancel + 3);
			assert((await query('project-new', {})).ok);
			await replaced;
			assert.notEqual((await snapshot()).project_generation, graph.project_generation);
			evidence.projectReplacement = true;
		}
	}
}
try {
	for (const reopen of [false, true]) {
		await check(reopen);
		await native.close();
		native = undefined;
	}
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(evidence, null, 2));
	console.log(evidence);
} catch (error) {
	if (native) {
		await native.page.screenshot({ path: path.join(root, 'failure.png') }).catch(() => {});
		await writeFile(path.join(root, 'failure.log'), native.log());
	}
	throw error;
} finally {
	server.close();
	server.closeAllConnections();
	await native?.close();
}
