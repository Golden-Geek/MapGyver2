import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyCreateMediaFileUi({ base, edit, post, directory }) {
	const { reference: matrix } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'File picker Matrix'
	});
	const browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	const stage = [];
	const bindings = new Map();
	const requested = [];
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	page.on('console', (message) => {
		if (message.type() === 'error') errors.push(message.text());
	});
	page.on('websocket', (socket) =>
		socket.on('framesent', ({ payload }) => {
			try {
				const frame = JSON.parse(String(payload));
				const operation = frame.intent?.payload;
				if (
					operation?.kind === 'InspectChannels' ||
					operation?.edit?.kind === 'CreateCellMediaByType'
				) {
					requested.push(operation);
				}
			} catch {
				/* Non-JSON frames do not contain media creation intents. */
			}
		})
	);
	const files = ['main.mov', 'main.png', 'cell.mp4', 'cell.webp'].map((file) =>
		path.join(directory, file)
	);
	await page.exposeFunction('selectTestMediaFile', ({ title }) => {
		const next = stage.shift();
		assert(next, 'Unexpected file dialog');
		assert.equal(title, `Choose ${next.kind === 'Audio Only' ? 'Audio' : next.kind} File`);
		return next.path;
	});
	const menu = (name) => page.getByRole('menuitem', { name, exact: true });
	const tab = (name) => page.getByRole('tab').filter({ hasText: name }).click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	const select = (name) => manager.getByRole('button', { name, exact: true }).click();
	const channels = (media) =>
		edit({ kind: 'InspectChannels', query: { media, start: 0, count: 1 } });
	async function until(read, condition) {
		const deadline = Date.now() + 7000;
		while (true) {
			const result = await read();
			if (condition(result)) return result;
			assert(Date.now() < deadline, JSON.stringify(result));
			await delay(30);
		}
	}
	async function press(name, file) {
		stage.push({ kind: name, path: file });
		// Keep the real HTTP/WebSocket workbench and replace only Tauri's native file dialog.
		await page.evaluate(() => {
			window.isTauri = true;
			window.__TAURI_INTERNALS__ = {
				async invoke(command, args) {
					if (command !== 'open_file_dialog') return null;
					window.isTauri = false;
					return window.selectTestMediaFile(args);
				}
			};
		});
		await menu(name).click();
		await until(
			() => ({ pending: stage.slice(), requested, errors }),
			({ pending }) => pending.length === 0
		);
	}
	const inspectManager = () => edit({ kind: 'InspectManager' });
	const inspectMatrix = () =>
		edit({ kind: 'Matrix', media: matrix.media, edit: { kind: 'Inspect' } });
	const findFile = async (media, file) => {
		await until(
			() => channels(media),
			({ page }) => page.channels[0]?.definition.source.file?.path === file
		);
	};
	try {
		await page.goto(base);
		await tab(/^Medias$/);
		for (const [index, kind] of ['Video', 'Picture'].entries()) {
			const prior = new Set((await inspectManager()).snapshot.media.map((entry) => entry.id));
			await manager.getByRole('button', { name: 'Add child item', exact: true }).first().click();
			await menu('Files').hover();
			await press(kind, files[index]);
			const { snapshot } = await until(inspectManager, (reply) =>
				reply.snapshot.media.some((entry) => !prior.has(entry.id))
			);
			const created = snapshot.media.find((entry) => !prior.has(entry.id));
			assert.equal(created.media_kind, kind);
			await findFile(created.id, files[index]);
			bindings.set(created.id, files[index]);
		}
		await select('File picker Matrix');
		await tab(/^Matrix(?::|$)/);
		for (const [index, kind] of ['Video', 'Picture', 'Video'].entries()) {
			const column = `Column ${index + 1}`;
			const add = page.getByRole('button', {
				name: `Add Media to Layer 1 / ${column}`,
				exact: true
			});
			// The Add Media button belongs to the hovered blank cell.
			const blank = page.getByRole('grid').getByRole('gridcell').nth(index);
			await blank.hover({ position: { x: 25, y: 20 } });
			await add.click();
			await menu('Files').hover();
			const file = files[index + 2] ?? null;
			await press(kind, file);
			const state = await until(inspectMatrix, (reply) =>
				reply.snapshot.cells.some(
					(entry) => entry.media && entry.definition.column === reply.snapshot.columns[index].id
				)
			);
			const cell = state.snapshot.cells.find(
				(entry) => entry.definition.column === state.snapshot.columns[index].id
			);
			assert.equal(cell.definition.settings.size, null);
			assert.equal(cell.definition.settings.fit_mode, 'Fit');
			const media = cell.media;
			bindings.set(media, file);
			if (file) await findFile(media, file);
			else assert.equal((await channels(media)).page.channels[0].definition.source.file, null);
		}
		const audio = page.getByRole('gridcell').filter({ hasText: 'cell-audio.wav' });
		const audioFile = path.join(directory, 'cell-audio.wav');
		await page
			.locator('[role="gridcell"][title="Layer 2 / Column 1"]')
			.hover({ position: { x: 25, y: 20 } });
		await page
			.getByRole('button', { name: 'Add Media to Layer 2 / Column 1', exact: true })
			.click();
		await menu('Audio Only').waitFor();
		assert(
			await menu('Audio Only').evaluate(
				(item) => item.previousElementSibling?.matches('hr') && !item.nextElementSibling
			),
			'Audio Only should be the last item, separated from the visual media types'
		);
		await press('Audio Only', audioFile);
		await until(inspectMatrix, ({ snapshot }) =>
			snapshot.cells.some(
				(cell) =>
					cell.layer === snapshot.items[1].id.id &&
					cell.definition.column === snapshot.columns[0].id &&
					cell.media === null
			)
		);
		await audio.waitFor();
		await page.getByText('Cell Parameters', { exact: true }).first().waitFor();
		const audioCell = await audio.getAttribute('data-cell-id');
		assert(audioCell);
		const visual = page.locator('[role="gridcell"][title="Layer 1 / Column 3"]');
		const visualCell = await visual.getAttribute('data-cell-id');
		assert(visualCell);
		const bounds = await visual.boundingBox();
		assert(bounds);
		await visual.hover({ position: { x: bounds.width * 0.6, y: bounds.height * 0.7 } });
		await page
			.getByRole('button', { name: 'Remove media from Layer 1 / Column 3', exact: true })
			.click();
		await until(inspectMatrix, ({ snapshot }) =>
			snapshot.cells.every((cell) => cell.id !== visualCell)
		);
		await until(
			() => visual.getAttribute('data-cell-id'),
			(id) => id === null
		);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await until(inspectMatrix, ({ snapshot }) =>
			snapshot.cells.some((cell) => cell.id === visualCell && cell.media)
		);
		const saved = path.join(directory, 'file-picker.mapgyver');
		assert((await post('/api/ui/project-save', { path: saved })).ok);
		await post('/api/ui/project-new', {});
		assert.equal((await post('/api/ui/project-load', { path: saved })).recovery ?? null, null);
		const { snapshot } = await inspectMatrix();
		assert.equal(snapshot.cells.filter((cell) => cell.media).length, 3);
		assert.equal(snapshot.cells.find((cell) => cell.id === audioCell)?.media, null);
		for (const [media, file] of bindings)
			assert.equal(
				(await channels(media)).page.channels[0].definition.source.file?.path ?? null,
				file
			);
		console.log(
			JSON.stringify({
				result: 'pass',
				scope:
					'Video, Picture and Audio Only dialogs, default Fit, menu separation, cancel, sparse removal and Undo, Save/New/Load'
			})
		);
	} finally {
		await browser.close();
	}
}
