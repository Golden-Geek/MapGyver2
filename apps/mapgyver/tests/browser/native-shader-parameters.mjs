import { CHANNELS } from './channels-inspector.mjs';
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const declaration = (name, label, value, type = 'float') => ({
	NAME: name,
	LABEL: label,
	TYPE: type,
	DEFAULT: value
});
const shader = (inputs, output = 'vec4(0.0, 0.0, 0.0, 1.0)') =>
	`/*${JSON.stringify({ INPUTS: inputs })}*/\nvoid main() { gl_FragColor = ${output}; }`;
const native = await openNativeEditor({
	development: process.argv.includes('--dev'),
	windowState: {
		version: 1,
		outer_position: { x: 24, y: 24 },
		local_position: { x: 24, y: 24 },
		outer_size: { width: 1440, height: 1000 },
		monitor: null,
		maximized: false
	}
});
let token;
async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}
async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const media = (payload) =>
	intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
async function wait(read, ready, description) {
	const deadline = Date.now() + 12000;
	while (true) {
		const value = await read();
		if (ready(value)) return value;
		assert(Date.now() < deadline, `${description}: ${JSON.stringify(value)}\n${native.log()}`);
		await delay(80);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Schema shader'
	});
	const inputs = await media({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Embedded shader'
	});
	const first = declaration('speed', 'Noise/Speed', 0.25);
	const last = declaration('quality', 'Noise/Quality', 2, 'long');
	const shaderFile = path.join(native.directory, 'Inputs.glsl');
	await writeFile(shaderFile, shader([first, last]));
	const configure = (reference, input) =>
		media({
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'Shader', format: 'GLSL', input }
		});
	await configure(reference, { kind: 'File', file: { kind: 'absolute', path: shaderFile } });
	const inspect = (target = reference) =>
		media({ kind: 'InspectShaderUniforms', reference: target });
	const waitRows = (target, names) =>
		wait(
			() => inspect(target),
			(value) => value.rows.map(({ name }) => name).join(',') === names.join(','),
			'Unexpected parameter order'
		);
	const tree = async (target = reference) => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const byId = new Map(nodes.map((node) => [node.node_id, node]));
		const channel = nodes.find((node) => node.uuid === target.channel);
		const child = (node, id) =>
			node.children.map((id) => byId.get(id)).find((node) => node.decl_id === id);
		return { channel, byId, child, parameters: child(channel, 'parameters') };
	};
	const fileState = await waitRows(reference, ['speed', 'quality']);
	assert(fileState.revision);
	const { byId, parameters, child } = await tree();
	const uniforms = child(parameters, 'parameters/shader_uniforms');
	const noise = child(uniforms, 'parameters/shader_uniforms/@Noise');
	assert.equal(noise.meta.label, 'Noise');
	const [speed, quality] = noise.children.map((id) => byId.get(id));
	assert.deepEqual(speed.data.param.value, { Float: 0.25 });
	assert.deepEqual(quality.data.param.value, { Int: 2 });
	await intent({
		kind: 'setParam',
		node: speed.node_id,
		value: { Float: 0.75 },
		behaviour: 'Append'
	});
	await writeFile(
		shaderFile,
		shader([
			{ ...first, DEFAULT: 0.5 },
			declaration('amount', 'Noise/Amount', 0.125),
			{ ...last, DEFAULT: 3 }
		])
	);
	const revised = await waitRows(reference, ['speed', 'amount', 'quality']);
	assert.notEqual(revised.revision, fileState.revision);
	assert.equal(revised.rows[0].parameter, speed.node_id);
	assert.equal(revised.rows[2].parameter, quality.node_id);
	const after = await wait(
		async () =>
			Object.fromEntries(
				[...(await tree()).byId].filter(([id]) => revised.rows.some((row) => row.parameter === id))
			),
		(nodes) => nodes[quality.node_id]?.data.param.value.Int === 3,
		'An unchanged parameter should follow its updated declaration default'
	);
	assert.deepEqual(after[speed.node_id].data.param.value, { Float: 0.75 });
	assert.deepEqual(after[revised.rows[1].parameter].data.param.value, { Float: 0.125 });
	assert.deepEqual(after[quality.node_id].data.param.value, { Int: 3 });

	await writeFile(
		shaderFile,
		shader([{ ...first, LABEL: 'Drift/Nested/Speed' }, declaration('amount', 'Amount', 0.125)])
	);
	await wait(
		async () => {
			const { byId, parameters, child } = await tree();
			const folder = child(parameters, 'parameters/shader_uniforms');
			const group = child(folder, 'parameters/shader_uniforms/@Drift');
			const nested = group && child(group, 'parameters/shader_uniforms/@Drift/@Nested');
			return nested?.children.map((id) => byId.get(id).uuid);
		},
		(ids) => ids?.length === 1 && ids[0] === speed.uuid,
		'A regrouped parameter should retain its UUID'
	);
	assert(!(await tree()).byId.has(quality.node_id));

	// Raw GLSL and ShaderToy both support the same label annotation while
	// retaining Golden's inline default/range syntax.
	const glsl =
		'// @label gain Beam/Gain\nuniform float gain; //0.375 [0, 1]\nvoid main(){fragColor = vec4(gain);}';
	await configure(inputs.reference, { kind: 'Embedded', code: glsl });
	const [{ parameter: gain }] = (await waitRows(inputs.reference, ['gain'])).rows;
	const embedded = await tree(inputs.reference);
	assert.deepEqual(embedded.byId.get(gain).data.param.value, { Float: 0.375 });
	assert(
		embedded.child(
			embedded.child(embedded.parameters, 'parameters/shader_uniforms'),
			'parameters/shader_uniforms/@Beam'
		)
	);
	const toy = JSON.stringify({
		renderpass: [
			{
				type: 'image',
				code: '// @label gain Light/Gain\nuniform float gain; //0.625 [0, 1]\nvoid mainImage(out vec4 c, in vec2 p){c = vec4(gain);}'
			}
		]
	});
	await configure(inputs.reference, { kind: 'Embedded', code: toy });
	await wait(
		async () => (await tree(inputs.reference)).byId.get(gain)?.data.param.value.Float,
		(v) => v === 0.625,
		'New declaration default'
	);

	// The Inspector only presents a detected format hint and the regular Golden parameters.
	const { page } = native;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Schema shader', exact: true })
		.click();
	const channel = page.locator(CHANNELS);
	const format = channel.getByTitle('Automatically detected shader format');
	await format.filter({ hasText: /^ISF$/ }).waitFor();
	assert.equal(await channel.getByRole('combobox', { name: 'Format', exact: true }).count(), 0);
	assert.equal(await channel.getByRole('button', { name: 'Add All', exact: true }).count(), 0);

	// A genuine Golden warning must include compiler detail and disappear on recovery.
	await writeFile(shaderFile, shader([first], 'missingSchemaShaderColor'));
	await wait(
		async () => (await tree()).channel,
		(node) => JSON.stringify(node).includes('missingSchemaShaderColor'),
		'Shader compile warning'
	);
	await writeFile(shaderFile, shader([first]));
	await wait(
		async () => (await tree()).channel,
		(node) => !JSON.stringify(node).includes('shader-compile'),
		'Shader warning should clear'
	);
	console.log(
		'Shader authoring automatically synchronized typed defaults, grouping, order, identity and compile warnings.'
	);
} finally {
	await native.close();
}
