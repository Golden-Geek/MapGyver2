import { webgl } from './webgl.js';
import { webgpu } from './webgpu.js';

const canvas = document.querySelector('canvas');
const status = document.querySelector('output');
const input = document.querySelector('input');
const button = document.querySelector('button');
const engine = document.documentElement.dataset.engine;
const visits = 1 + Number(localStorage.getItem('visits') ?? '0');
localStorage.setItem('visits', String(visits));
let clicks = 0;
let frame = 0;

button.addEventListener('click', () => {
	clicks++;
	updateStatus();
});
input.addEventListener('input', updateStatus);
window.addEventListener('resize', updateStatus);

function updateStatus() {
	status.value = `${engine} | ${innerWidth} × ${innerHeight} | visits ${visits} | clicks ${clicks} | text ${input.value}`;
}

try {
	const capture = new URLSearchParams(location.search).has('qualify');
	const bits = capture ? 20 : 12;
	const draw = engine === 'webgpu' ? await webgpu(canvas, bits) : webgl(canvas, bits);
	if (capture) {
		const { recordFrameTiming } = await import('./frame-timing.js');
		await recordFrameTiming(canvas, draw);
	} else {
		updateStatus();
		requestAnimationFrame(function paint() {
			const width = Math.round(innerWidth * devicePixelRatio);
			const height = Math.round(innerHeight * devicePixelRatio);
			if (canvas.width !== width || canvas.height !== height) {
				canvas.width = width;
				canvas.height = height;
			}
			// Low twelve bits of the frame run left to right through the upper half.
			// A pure red, green or blue lower half encodes the interaction state.
			const interaction = (clicks + Array.from(input.value).length) % 3;
			draw(frame++ & 4095, interaction);
			requestAnimationFrame(paint);
		});
	}
} catch (error) {
	status.value = String(error);
	if (new URLSearchParams(location.search).has('qualify')) {
		await fetch('/error', { method: 'POST', body: String(error) });
	}
	throw error;
}
