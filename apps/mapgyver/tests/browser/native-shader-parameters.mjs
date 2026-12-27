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
	await writeFile(
		shaderFile,
		shader([
			first,
			{ NAME: 'sourceImage', TYPE: 'image' },
			last,
			{ NAME: 'normal_map', TYPE: 'image', LABEL: 'flowMap' }
		])
	);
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
	const waitTextures = (target, labels, visible) =>
		wait(
			async () => {
				const { parameters, byId, child } = await tree(target);
				const folder = child(parameters, 'parameters/shader_textures');
				return {
					shown: folder.meta.presentation?.show_in_inspector_content !== false,
					slots: folder.children.map((id) => byId.get(id))
				};
			},
			({ shown, slots }) =>
				shown === visible.length > 0 &&
				slots.map(({ meta }) => meta.label).join('|') === labels.join('|') &&
				slots
					.flatMap(({ meta }, slot) =>
						meta.presentation?.show_in_inspector_content === false ? [] : [slot]
					)
					.join(',') === visible.join(','),
			`Expected texture labels ${labels.join(', ')} and visible slots ${visible.join(', ')}`
		).then(({ slots }) => slots);
	const fileState = await waitRows(reference, ['speed', 'quality']);
	assert(fileState.revision);
	const fileSlots = await waitTextures(
		reference,
		['Source Image', 'Flow Map', 'Texture 2', 'Texture 3'],
		[0, 1]
	);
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
	const genericSlots = await waitTextures(
		reference,
		['Texture 0', 'Texture 1', 'Texture 2', 'Texture 3'],
		[]
	);
	assert.deepEqual(
		genericSlots.map(({ uuid }) => uuid),
		fileSlots.map(({ uuid }) => uuid)
	);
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
		'// @label gain Beam/Gain\n// @label iChannel0 sourceImage\n#define vector_map iChannel1\n#define unused iChannel2\n#if 0\n#define inactive iChannel3\nvec4 off() { return texture(inactive, vec2(0.5)); }\n#endif\nuniform float gain; //0.375 [0, 1]\nvoid main(){\n#ifdef iChannel0\nfragColor = gain * (texture(iChannel0, vec2(0.5)) + texture(vector_map, vec2(0.5)));\n#endif\n}';
	await configure(inputs.reference, { kind: 'Embedded', code: glsl });
	const [{ parameter: gain }] = (await waitRows(inputs.reference, ['gain'])).rows;
	const embedded = await tree(inputs.reference);
	const glslLabels = ['Source Image', 'Vector Map', 'Unused', 'Inactive'];
	const glslSlots = await waitTextures(inputs.reference, glslLabels, [0, 1]);
	const { reference: inputMedia } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Texture source'
	});
	await intent({
		kind: 'setParam',
		node: glslSlots[0].node_id,
		value: { Reference: { uuid: inputMedia.media } },
		behaviour: 'Append'
	});
	assert.deepEqual(embedded.byId.get(gain).data.param.value, { Float: 0.375 });
	assert(
		embedded.child(
			embedded.child(embedded.parameters, 'parameters/shader_uniforms'),
			'parameters/shader_uniforms/@Beam'
		)
	);
	const toy = JSON.stringify({
		renderpass: [
			{ type: 'common', code: '// @label iChannel0 liveFeed\n#define feed iChannel0' },
			{
				type: 'buffer',
				name: 'Buffer A',
				code: 'void mainImage(out vec4 c, in vec2 p){c = vec4(0.0);}',
				outputs: [{ id: 1 }]
			},
			{
				type: 'image',
				code: '// @label gain Light/Gain\n// @label iChannel2 overlay_image\n// iChannel1 is unused\nuniform float gain; //0.625 [0, 1]\nvoid mainImage(out vec4 c, in vec2 p){vec2 uv = p / iResolution.xy; c = gain * (texture(feed, uv) + texture(iChannel2, uv) + texture(iChannel3, uv));}',
				inputs: [{ ctype: 'buffer', channel: 3, id: 1 }]
			}
		]
	});
	const code = embedded.child(embedded.parameters, 'parameters/shader_code');
	await intent({
		kind: 'setParam',
		node: code.node_id,
		value: { Str: toy },
		behaviour: 'Append'
	});
	const toyLabels = ['Live Feed', 'Texture 1', 'Overlay Image', 'Texture 3'];
	const toySlots = await waitTextures(inputs.reference, toyLabels, [0, 2]);
	assert.deepEqual(
		toySlots.map(({ uuid }) => uuid),
		glslSlots.map(({ uuid }) => uuid)
	);
	assert.equal(toySlots[0].data.param.value.Reference.uuid, inputMedia.media);
	await wait(
		async () => (await tree(inputs.reference)).byId.get(gain)?.data.param.value.Float,
		(v) => v === 0.625,
		'New declaration default'
	);
	await intent({ kind: 'undo' });
	const undoneSlots = await waitTextures(inputs.reference, glslLabels, [0, 1]);
	assert.equal(undoneSlots[0].data.param.value.Reference.uuid, inputMedia.media);
	await intent({ kind: 'redo' });
	const redoneSlots = await waitTextures(inputs.reference, toyLabels, [0, 2]);
	assert.equal(redoneSlots[0].data.param.value.Reference.uuid, inputMedia.media);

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
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Embedded shader', exact: true })
		.click();
	const textureGroup = channel.getByRole('switch', { name: 'Textures', exact: true });
	if ((await textureGroup.getAttribute('aria-checked')) === 'false')
		await textureGroup.press('Enter');
	await channel.getByText('Live Feed', { exact: true }).waitFor();
	await channel.getByText('Overlay Image', { exact: true }).waitFor();
	assert.equal(await channel.getByText('Texture 1', { exact: true }).count(), 0);
	assert.equal(await channel.getByText('Texture 3', { exact: true }).count(), 0);
	await intent({
		kind: 'setParam',
		node: code.node_id,
		value: {
			Str: '// @format FragCoord\nuniform sampler2D cameraImage;\nvoid main() { fragColor = textureLod(cameraImage, gl_FragCoord.xy / u_resolution, 0.0); }'
		},
		behaviour: 'Append'
	});
	const fragCoordSlots = await waitTextures(
		inputs.reference,
		['Camera Image', 'Texture 1', 'Texture 2', 'Texture 3'],
		[0]
	);
	assert.equal(fragCoordSlots[0].uuid, glslSlots[0].uuid);
	assert.equal(fragCoordSlots[0].data.param.value.Reference.uuid, inputMedia.media);
	await channel.getByText('Camera Image', { exact: true }).waitFor();
	console.log(
		'Shader authoring synchronized typed defaults, texture labels and bindings, grouping, identity and compile warnings.'
	);
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
