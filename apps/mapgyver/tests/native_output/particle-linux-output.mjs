import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { linuxOutputImage, linuxOutputWindows, linuxRootBounds } from './linux_x11_windows.mjs';
import { westonOutputs } from './weston_x11_outputs.mjs';

async function readOutput(window) {
	const image = await linuxOutputImage(window);
	return image ? { image, extent: window.bounds.extent } : null;
}

async function westonDisplay(screen, snapshot) {
	const deadline = Date.now() + 8000;
	do {
		const graph = await snapshot();
		const byId = new Map(graph.nodes.map((node) => [node.node_id, node]));
		const root = graph.nodes.find((node) => node.uuid === screen);
		assert(root, 'The fixture Screen must be in the graph');
		const pending = [root];
		while (pending.length) {
			const node = pending.pop();
			if (node.decl_id === 'parameters/display') {
				const param = node.data.param;
				const schema = graph.schema.enums?.find(({ enum_id }) => enum_id === param.enum_options_id);
				const options = schema?.variants ?? param.constraints?.enum_options ?? [];
				const display = options.find(({ variant_id }) => variant_id.startsWith('wayland:screen1:'));
				if (display) return display.variant_id;
			}
			pending.push(...(node.children ?? []).map((id) => byId.get(id)));
		}
		await delay(120);
	} while (Date.now() < deadline);
	assert.fail('The Screen Inspector did not receive the fixture Weston display');
}

export async function openLinuxParticleOutput({ mode, pid, screen, snapshot }) {
	assert.equal(process.platform, 'linux');
	assert.equal(process.env.GDK_BACKEND, mode, 'Use the requested native desktop backend');
	if (mode === 'wayland') {
		// The second output of the fixture-owned Weston compositor is the independent observer.
		// Do not take exclusive control of a real display from an arbitrary desktop session.
		assert(process.env.MAPGYVER_TEST_WAYLAND_SCALES, 'Start the isolated Weston fixture');
		const [, output] = await westonOutputs();
		const display = await westonDisplay(screen, snapshot);
		return {
			target: { kind: 'Fullscreen', display },
			read: () => readOutput(output)
		};
	}

	const extent = { width: 640, height: 360 };
	const root = await linuxRootBounds();
	const bounds = { left: 24, top: 24, extent };
	assert(root.extent.width >= bounds.left + extent.width);
	assert(root.extent.height >= bounds.top + extent.height);
	async function output() {
		const windows = await linuxOutputWindows(pid);
		assert(windows.length < 2, 'The app created duplicate Screen windows');
		return windows[0];
	}
	return {
		target: { kind: 'Rectangle', bounds },
		async read() {
			const window = await output();
			if (!window?.visible) return null;
			assert.deepEqual(window.bounds, bounds);
			return readOutput(window);
		},
		async retired() {
			return (await output()) === undefined;
		}
	};
}
