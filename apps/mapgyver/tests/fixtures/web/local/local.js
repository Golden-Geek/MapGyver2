import { createPainter } from './gpu/paint.js';

const persisted = 'site-storage';
const live = 'current-page';
const colors = {
	clean: [0, 1, 0, 1],
	clicked: [1, 1, 0, 1],
	reloaded: [0, 1, 1, 1],
	reopened: [0, 0, 1, 1],
	inconsistent: [1, 0, 1, 1]
};

try {
	const image = document.querySelector('img');
	await image.decode();
	const style = getComputedStyle(document.body).getPropertyValue('--local-style').trim();
	if (!isSecureContext || style !== 'loaded' || image.naturalWidth !== 2)
		throw new Error('Local assets or the HTTPS origin are unavailable');
	for (const resource of [
		'../web-private.txt',
		'./%2E%2E%2Fweb-private.txt',
		'./outside/web-private.txt'
	]) {
		if ((await fetch(resource)).status !== 404) throw new Error(`Unexpected access to ${resource}`);
	}
	const paint = await createPainter(document.querySelector('canvas'));
	const stored = localStorage.getItem(persisted) === 'selected';
	const cookie = document.cookie.split('; ').includes('web-fixture=selected');
	paint(
		colors[
			stored !== cookie
				? 'inconsistent'
				: sessionStorage.getItem(live) === 'selected'
					? 'reloaded'
					: stored
						? 'reopened'
						: 'clean'
		]
	);
	window.addEventListener('click', () => {
		localStorage.setItem(persisted, 'selected');
		sessionStorage.setItem(live, 'selected');
		document.cookie = 'web-fixture=selected; Secure; SameSite=Strict; Path=/; Max-Age=86400';
		paint(colors.clicked);
	});
} catch (error) {
	// Keep a failure visible in the output and record its cause in the browser log.
	console.error(error);
	document.querySelector('canvas').hidden = true;
}
