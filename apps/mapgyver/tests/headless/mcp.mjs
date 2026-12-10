// Run from the repository root with the locked Golden MCP dependencies installed.
import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const require = createRequire(
	new URL('../../../../golden/tools/mcp/package.json', import.meta.url)
);
const { Client } = require('@modelcontextprotocol/sdk/client/index.js');
const { StdioClientTransport } = require('@modelcontextprotocol/sdk/client/stdio.js');
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-mcp-'));
const host = await openInitialScreenHeadless(directory);
try {
	for (const product of [false, true]) {
		const client = new Client({ name: 'authoring-check', version: '1' });
		const transport = new StdioClientTransport({
			command: process.execPath,
			args: [product ? 'tools/mapgyver/mcp.mjs' : 'golden/tools/mcp/server.mjs'],
			env: { ...process.env, GOLDEN_HOST_URL: host.base }
		});
		async function call(name, args = {}) {
			const reply = await client.callTool({ name, arguments: args });
			assert(!reply.isError, reply.content[0]?.text);
			return JSON.parse(reply.content[0].text);
		}
		try {
			await client.connect(transport);
			const { tools } = await client.listTools();
			assert(tools.some((tool) => tool.name === 'golden_list_nodes'));
			assert.equal(
				tools.some((tool) => tool.name === 'mapgyver_create_media'),
				product
			);
			const graph = await call('golden_list_nodes', { limit: 1 });
			assert.equal(graph.nodes.length, 1);
			const node = await call('golden_get_node', { node: graph.nodes[0].node_id });
			assert.equal(node.uuid, graph.nodes[0].uuid);
			if (!product) continue;

			const { reference } = await call('mapgyver_create_media', {
				media_kind: 'Matrix',
				label: 'MCP stage'
			});
			const listed = (await call('mapgyver_list_media')).media.find(
				(item) => item.id === reference.media
			);
			assert.equal(listed.label, 'MCP stage');
			assert.equal(listed.media_kind, 'Matrix');
			const viewport = await call('mapgyver_inspect_matrix', { media: listed.id, axis_count: 1 });
			assert.equal(viewport.media, reference.media);
			assert.equal(viewport.columns.length, 1);
			assert(viewport.axis_total > viewport.columns.length);
			const matrix = (await call('golden_list_nodes', { node_type: 'mapgyver.media' })).nodes.find(
				(item) => item.uuid === listed.id
			);
			const { nodes } = await call('golden_list_nodes', {
				root: matrix.node_id,
				depth: 8,
				limit: 200
			});
			const opacity = nodes.find((item) => item.decl_id === 'parameters/opacity');
			assert(opacity, 'Matrix exposes an authored opacity parameter');
			const parameter = { node: opacity.node_id };
			const before = (await call('golden_get_node', parameter)).data.param.value;
			await call('golden_set_parameter', { ...parameter, value: { Float: 0.375 } });
			assert.deepEqual((await call('golden_get_node', parameter)).data.param.value, {
				Float: 0.375
			});
			await call('golden_undo');
			assert.deepEqual((await call('golden_get_node', parameter)).data.param.value, before);
			const bad = await client.callTool({
				name: 'mapgyver_inspect_matrix',
				arguments: { media: node.uuid }
			});
			assert.equal(bad.isError, true);
			await call('golden_undo');
			assert(
				!(await call('mapgyver_list_media')).media.some((item) => item.id === reference.media)
			);
			await call('golden_redo');
			assert((await call('mapgyver_list_media')).media.some((item) => item.id === reference.media));
		} finally {
			await client.close();
		}
	}
	console.log(
		'Golden and MapGyver MCP discovery, live graph, media creation, Matrix inspection and history passed.'
	);
} finally {
	await host.close();
	await rm(directory, { recursive: true, force: true });
}
