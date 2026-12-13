import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { resolve } from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(resolve('target/sequence-transport-keyboard-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	await page.goto(host.base);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp('^' + name + '$') });
	await tab('Medias').click();
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	await medias.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Compositing', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Sequence', exact: true }).click();
	await medias.getByRole('button', { name: 'Sequence', exact: true }).click();
	await tab('Sequence Editor').click();
	const timeline = page.getByRole('group', { name: 'Sequence timeline', exact: true });
	const play = timeline.getByRole('button', { name: 'Play', exact: true });
	const pause = timeline.getByRole('button', { name: 'Pause', exact: true });
	const ruler = timeline.getByRole('slider', { name: 'Sequence playhead' });
	const position = async () => Number(await ruler.getAttribute('aria-valuenow'));
	const waitForAdvance = (from) =>
		page.waitForFunction(
			(from) =>
				Number(
					document.querySelector('[aria-label="Sequence playhead"]').getAttribute('aria-valuenow')
				) >
				from + 200,
			from
		);

	// Clicking the timeline is enough to enable the shortcut. Holding Space does not retoggle.
	await ruler.click({ position: { x: 5, y: 5 } });
	await page.keyboard.down('Space');
	await pause.waitFor();
	const beforeRepeat = await position();
	await page.keyboard.down('Space');
	await waitForAdvance(beforeRepeat);
	await page.keyboard.up('Space');
	await tab('Sequence Editor').focus();
	const beforeOutside = await position();
	await page.keyboard.press('Space');
	await waitForAdvance(beforeOutside);
	await timeline.focus();
	await page.keyboard.press('Space');
	await play.waitFor();

	// Another control inside the timeline keeps its own Space behavior.
	const loop = timeline.getByRole('button', { name: 'Loop', exact: true });
	const wasLooping = await loop.getAttribute('aria-pressed');
	await loop.press('Space');
	await timeline.locator(`[aria-label="Loop"][aria-pressed="${wasLooping === 'false'}"]`).waitFor();
	await play.waitFor();

	await timeline.getByRole('button', { name: 'Current time', exact: true }).dblclick();
	const clock = timeline.getByRole('textbox', { name: 'Current time', exact: true });
	await clock.fill('1');
	await clock.press('End');
	await clock.press('Space');
	assert.equal(await clock.inputValue(), '1 ');
	await clock.press('Escape');
	await play.waitFor();

	const overview = timeline.getByRole('slider', { name: 'Visible time range' });
	const readView = async () =>
		(await overview.getAttribute('aria-valuetext'))
			.replace(' milliseconds', '')
			.split(' to ')
			.map(Number);
	const expectView = (start, end) =>
		overview.and(page.locator(`[aria-valuetext="${start} to ${end} milliseconds"]`)).waitFor();
	async function expectAnimatedView(key, start, end) {
		const [fromStart, fromEnd] = await readView();
		const witness = await timeline.evaluateHandle((element) => {
			const spans = [];
			const observer = new MutationObserver(() => {
				const [start, end] = element
					.querySelector('[aria-label="Visible time range"]')
					.getAttribute('aria-valuetext')
					.replace(' milliseconds', '')
					.split(' to ')
					.map(Number);
				spans.push(end - start);
			});
			observer.observe(element, {
				attributes: true,
				attributeFilter: ['aria-valuetext'],
				subtree: true
			});
			return { observer, spans };
		});
		try {
			await page.keyboard.press(key);
			await expectView(start, end);
			const widths = await witness.evaluate(({ spans }) => spans);
			const from = fromEnd - fromStart;
			const to = end - start;
			assert.ok(
				widths.some((width) => width > Math.min(from, to) && width < Math.max(from, to)),
				`${key.toUpperCase()} should animate through an intermediate zoom, got ${widths}`
			);
		} finally {
			await witness.evaluate(({ observer }) => observer.disconnect());
			await witness.dispose();
		}
	}
	await overview.press('ArrowUp');
	const zoomed = await readView();
	await tab('Sequence Editor').press('h');
	assert.deepEqual(await readView(), zoomed, 'H is scoped to the timeline');
	await overview.press('f');
	assert.deepEqual(await readView(), zoomed, 'F without a timed selection keeps the view');
	await expectAnimatedView('h', 0, 30000);

	const cueBar = timeline.getByRole('button', { name: 'Cue bar insertion area' });
	await cueBar.dblclick({ position: { x: 5, y: 7 } });
	const cue = timeline.getByRole('button', { name: 'Cue', exact: true });
	await cue.click();
	const parked = await position();
	await expectAnimatedView('f', 0, 1000);
	assert.equal(await position(), parked, 'Framing does not seek');
	await timeline.getByRole('button', { name: 'Current time', exact: true }).dblclick();
	await clock.fill('');
	await clock.press('f');
	await clock.press('h');
	assert.equal(await clock.inputValue(), 'fh');
	assert.deepEqual(await readView(), [0, 1000], 'Text entry does not change the view');
	await clock.press('Escape');
	await overview.press('h');
	await expectView(0, 30000);

	await overview.press('ArrowUp');
	const beforeScrub = await readView();
	const bounds = await ruler.boundingBox();
	await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
	await page.mouse.down();
	await page.keyboard.press('h');
	assert.deepEqual(await readView(), beforeScrub, 'H does not interrupt a held scrub');
	await page.mouse.up();
	await overview.press('h');
	await expectView(0, 30000);

	// Home must win over the ruler's in-flight wheel animation and keep keyboard focus.
	await overview.dispatchEvent('wheel', { deltaY: -120 });
	await overview.press('h');
	await page.waitForFunction(() => {
		const slider = document.querySelector('[aria-label="Visible time range"]');
		return slider === document.activeElement;
	});
	await page.waitForTimeout(200); // Let the superseded ruler animation reach its old deadline.
	assert.deepEqual(await readView(), [0, 30000]);

	await page.emulateMedia({ reducedMotion: 'reduce' });
	await overview.press('f');
	assert.deepEqual(await readView(), [0, 1000], 'Reduced motion frames the cue immediately');
	await overview.press('h');
	assert.deepEqual(
		await readView(),
		[0, 30000],
		'Reduced motion restores the full view immediately'
	);

	console.log(
		'PASS Sequence timeline shortcuts preserve focus and text entry, and F/H animate with reduced motion support'
	);
} finally {
	await browser?.close();
	await host.close();
}
