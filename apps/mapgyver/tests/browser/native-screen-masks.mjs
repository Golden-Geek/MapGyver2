import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { screenParameterControls } from './screen-parameters.mjs';

const host = await openNativeEditor();
const { page } = host;
let token;
async function post(route, payload) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route} ${response.status}`);
	return await response.json();
}
async function edit(payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.screens',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
async function waitFor(test, label) {
	const deadline = Date.now() + 12000;
	while (!(await test())) {
		if (Date.now() > deadline) throw new Error(`${label}\n${host.log()}`);
		await delay(60);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { snapshot } = await edit({ kind: 'InspectManager' });
	const [screen] = snapshot.screens;
	const [surface] = screen.surfaces;
	await edit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			target: {
				kind: 'Spout',
				sender: 'Native Mask Editor Test',
				extent: { width: 640, height: 360 }
			}
		}
	});
	await edit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, calibration: 'ColorBars' }
	});
	const { mask } = await edit({ kind: 'AddMask', screen: screen.id, shape: 'Rectangle' });
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: screen.label, exact: true })
		.click();
	await tab('Screen Warping').click();

	const editor = page.locator('[data-panel-id="screen-warp"]');
	const preview = editor.locator('.native-preview[data-native-overlays="true"]');
	const box = await editor.locator('svg.mask-guides').boundingBox();
	assert(box);
	const point = (x, y) => [box.x + box.width * x, box.y + box.height * y];
	const nativeHit = (point, view = preview) =>
		view.evaluate(async (node, point) => {
			const result = await window.__TAURI_INTERNALS__.invoke('native_presentation_control', {
				request: JSON.stringify({
					kind: 'Pointer',
					session: node.dataset.previewSession,
					view: node.dataset.previewView,
					source: node.dataset.previewSource,
					point
				})
			});
			return JSON.parse(result).sample?.hit;
		}, point);
	await waitFor(
		async () => (await nativeHit(point(0.45, 0.45))) === `mask-body:${mask}`,
		'Mask interior must be selectable with guides off through native hit testing'
	);
	await page.mouse.click(...point(0.45, 0.45));
	const controls = screenParameterControls(page);
	assert.equal(await controls.choice('Shape').inputValue(), 'Rectangle');

	async function maskState(uuid = mask) {
		const { nodes, history } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const owner = nodes.find((node) => node.uuid === uuid);
		const folder = nodes.find(
			(node) => owner.children.includes(node.node_id) && node.decl_id === 'parameters'
		);
		const parameter = (name) =>
			nodes.find(
				(node) => folder.children.includes(node.node_id) && node.decl_id === `parameters/${name}`
			).data.param.value;
		return { center: parameter('center').Vec2, feather: parameter('feather').Float, history };
	}
	const center = () => maskState();
	const before = await center();
	const handle = editor.getByRole('button', { name: 'Mask center', exact: true });
	const hit = await handle.getAttribute('data-native-hit-id');
	await waitFor(
		async () => (await nativeHit(point(0.5, 0.5))) === hit,
		'Mask center must have a presented hit target'
	);
	await page.mouse.move(...point(0.5, 0.5));
	await page.mouse.down();
	try {
		await page.mouse.move(...point(0.67, 0.56), { steps: 8 });
		await waitFor(async () => {
			const {
				center: [x, y],
				history
			} = await center();
			return history.active_edit_session && Math.abs(x - 0.67) < 0.02 && Math.abs(y - 0.56) < 0.02;
		}, 'Native projected pointer must write the mask geometry while held');
	} finally {
		await page.mouse.up();
	}
	await waitFor(
		async () => !(await center()).history.active_edit_session,
		'Native edit must close on pointer release'
	);
	const moved = await center();
	assert(Math.abs(moved.center[0] - 0.67) < 0.02 && Math.abs(moved.center[1] - 0.56) < 0.02);
	assert.equal(moved.history.undo_len, before.history.undo_len + 1);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await waitFor(
		async () => (await center()).center.every((value, i) => value === before.center[i]),
		'Undo restores the native mask center'
	);
	await waitFor(
		async () => (await nativeHit(point(0.5, 0.5))) === hit,
		'Mask center must return after Undo'
	);
	await page.mouse.move(...point(0.5, 0.5));
	await page.mouse.down();
	try {
		await page.mouse.move(...point(0.65, 0.57), { steps: 6 });
		await waitFor(
			async () => (await center()).center[0] > 0.6,
			'The second drag must reach the engine'
		);
		await page.keyboard.press('Escape');
		await waitFor(async () => {
			const current = await center();
			return (
				!current.history.active_edit_session &&
				current.center.every((value, i) => value === before.center[i])
			);
		}, 'Escape must restore the mask geometry and close its edit');
	} finally {
		await page.mouse.up();
	}
	const { mask: bezier } = await edit({ kind: 'AddMask', screen: screen.id, shape: 'Bezier' });
	async function anchors() {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const owner = nodes.find((node) => node.uuid === bezier);
		return owner.children
			.map((id) => nodes.find((node) => node.node_id === id))
			.filter((node) => node.node_type === 'mapgyver.screen.mask.point')
			.map((node) => {
				const folder = nodes.find(
					(child) => node.children.includes(child.node_id) && child.decl_id === 'parameters'
				);
				return Object.fromEntries(
					nodes
						.filter((child) => folder.children.includes(child.node_id))
						.map((child) => [child.decl_id.split('/')[1], child.data.param.value])
				);
			});
	}
	const manager = page.getByRole('region', { name: 'Screens', exact: true });
	const bezierRow = manager.getByRole('treeitem', { name: 'Bezier Mask', exact: true });
	await bezierRow.waitFor();
	assert.equal(await bezierRow.getAttribute('aria-expanded'), null);
	assert.equal(await bezierRow.getByRole('button', { name: 'Add child item' }).count(), 0);
	assert.equal(await manager.getByRole('treeitem', { name: /Bezier Point/ }).count(), 0);
	await waitFor(
		async () => (await nativeHit(point(0.43, 0.43))) === `mask-body:${bezier}`,
		'The new Bézier interior must have a presented hit target'
	);
	await page.mouse.click(...point(0.43, 0.43));
	await editor.getByRole('button', { name: 'Bézier anchor 1', exact: true }).waitFor();
	const onCurve = point(0.3225, 0.3225);
	await waitFor(
		async () => (await nativeHit(onCurve)) === `mask-body:${bezier}`,
		'Bézier segment must route native presses to the mask'
	);
	async function doubleClick(at) {
		await page.mouse.click(...at);
		// Native preview projects each physical release before accepting the next press.
		await delay(120);
		await page.mouse.click(...at);
	}
	await doubleClick(onCurve);
	await waitFor(
		async () => (await anchors()).length === 5,
		'Native double-click must split the cubic'
	);
	const inserted = (await anchors())[1].anchor.Vec2;
	const handleAt = (name) => editor.getByRole('button', { name, exact: true });
	const insertedId = await handleAt('Bézier anchor 2').getAttribute('data-native-hit-id');
	await waitFor(
		async () => (await nativeHit(point(...inserted))) === insertedId,
		'Inserted anchor must have a native hit target'
	);
	await doubleClick(point(...inserted));
	await waitFor(
		async () => (await anchors()).length === 4,
		'Native double-click must remove the anchor'
	);

	const first = (await anchors())[0];
	await page.mouse.click(...point(...first.anchor.Vec2));
	const outgoing = handleAt('Outgoing Bézier handle');
	const outgoingId = await outgoing.getAttribute('data-native-hit-id');
	const tangentAt = (item) => point(...item.anchor.Vec2.map((v, i) => v + item.outgoing.Vec2[i]));
	await waitFor(
		async () => (await nativeHit(tangentAt(first))) === outgoingId,
		'Selected anchor must expose native tangent controls'
	);
	async function dragTangent(from, to, shift = false) {
		if (shift) await page.keyboard.down('Shift');
		await page.mouse.move(...tangentAt(from));
		await page.mouse.down();
		try {
			await page.mouse.move(...point(...to), { steps: 8 });
		} finally {
			await page.mouse.up();
			if (shift) await page.keyboard.up('Shift');
		}
	}
	const parallel = ({ incoming: { Vec2: a }, outgoing: { Vec2: b } }) =>
		Math.abs(a[0] * b[1] - a[1] * b[0]) < 0.00001 && a[0] * b[0] + a[1] * b[1] < 0;
	await dragTangent(first, [0.34, 0.36]);
	await waitFor(async () => {
		const [anchor] = await anchors();
		return anchor.outgoing.Vec2[0] > 0.07 && parallel(anchor) && anchor.linked.Bool;
	}, 'Linked tangents must move together');
	await waitFor(
		async () => !(await center()).history.active_edit_session,
		'Linked drag must finish'
	);
	const [linked] = await anchors();
	assert(
		Math.abs(Math.hypot(...linked.incoming.Vec2) - Math.hypot(...first.incoming.Vec2)) < 0.00001
	);
	await waitFor(
		async () => (await nativeHit(tangentAt(linked))) === outgoingId,
		'Tangent must be hittable at its new position'
	);
	await dragTangent(linked, [0.14, 0.42], true);
	await waitFor(async () => {
		const [anchor] = await anchors();
		return anchor.outgoing.Vec2[0] < -0.07 && !parallel(anchor) && !anchor.linked.Bool;
	}, 'Shift-drag must unlink tangents');
	await waitFor(
		async () => !(await center()).history.active_edit_session,
		'Shift-drag must finish'
	);
	const [unlinked] = await anchors();
	assert.deepEqual(unlinked.incoming, linked.incoming);
	await waitFor(
		async () => (await nativeHit(tangentAt(unlinked))) === outgoingId,
		'Unlinked tangent must be hittable at its new position'
	);
	await doubleClick(tangentAt(unlinked));
	await waitFor(async () => {
		const [anchor] = await anchors();
		return parallel(anchor) && anchor.linked.Bool;
	}, 'Double-clicking a tangent must relink it');

	await tab('Screens').click();
	await manager.getByRole('button', { name: surface.label, exact: true }).click();
	await tab('Surface Source').click();
	const sourceEditor = page.getByRole('application', { name: 'Surface source view' });
	await sourceEditor.getByRole('button', { name: 'Masks', exact: true }).click();
	await sourceEditor.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Circle Mask', exact: true }).click();
	const surfaceCenter = sourceEditor.getByRole('button', { name: 'Mask center', exact: true });
	await surfaceCenter.waitFor();
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const owner = nodes.find((node) => node.uuid === surface.reference.surface);
	const surfaceMask = nodes.find(
		(node) => owner.children.includes(node.node_id) && node.node_type === 'mapgyver.screen.mask'
	);
	assert(surfaceMask, 'The Surface owns the mask made from its editor');
	await waitFor(
		async () => (await controls.choice('Shape').inputValue()) === 'Circle',
		'Surface mask Inspector'
	);
	const feather = controls.number('Feather');
	await feather.click();
	await feather.fill('12');
	await feather.press('Tab');
	await waitFor(
		async () => (await maskState(surfaceMask.uuid)).feather === 12,
		'Inspector feather write'
	);
	const sourcePreview = sourceEditor.locator('.native-preview[data-native-overlays="true"]');
	const sourceBox = await sourceEditor.locator('svg.mask-guides').boundingBox();
	assert(sourceBox);
	const at = (x, y) => [sourceBox.x + x * sourceBox.width, sourceBox.y + y * sourceBox.height];
	const surfaceHit = await surfaceCenter.getAttribute('data-native-hit-id');
	await waitFor(
		async () => (await nativeHit(at(0.5, 0.5), sourcePreview)) === surfaceHit,
		'Surface mask hit'
	);
	await page.mouse.move(...at(0.5, 0.5));
	await page.mouse.down();
	try {
		await page.mouse.move(...at(0.61, 0.54), { steps: 6 });
		await waitFor(async () => {
			const {
				center: [x, y],
				history
			} = await maskState(surfaceMask.uuid);
			return history.active_edit_session && Math.abs(x - 0.61) < 0.02 && Math.abs(y - 0.54) < 0.02;
		}, 'Surface mask center must update while dragging');
	} finally {
		await page.mouse.up();
	}
	await waitFor(
		async () => !(await maskState(surfaceMask.uuid)).history.active_edit_session,
		'Surface mask gesture closes'
	);
	await sourceEditor.getByRole('button', { name: 'Crop', exact: true }).click();
	await sourceEditor.getByRole('button', { name: 'Select source crop' }).waitFor();
	console.log(
		'Native mask controls passed screen editing, surface creation and dragging, feather editing, and switching back to crop.'
	);
} finally {
	await host.close();
}
