import { connectExtensionPanel, type ExtensionPanelTarget } from 'golden_ui/extensions/panel';
import { attachExtensionViewport, pointerSamples, type Point } from 'golden_ui/extensions/viewport';

const golden = connectExtensionPanel();
attachExtensionViewport(golden, document.querySelector('img')!);
const canvas = document.querySelector('canvas')!;
const ctx = canvas.getContext('2d')!;
const status = document.querySelector<HTMLElement>('#status')!;
const hint = status.textContent;
const radius = document.querySelector<HTMLInputElement>('#radius')!;
const inputs = [...document.querySelectorAll('input')];
const sampleLimit = 256;

type Stroke = { pointer: number; target: string; radius: number; points: Point[] };
let target: ExtensionPanelTarget | null = null;
let stroke: Stroke | null = null;
let committing = false;
let frame = 0;

const pathFor = (input: HTMLInputElement) =>
	(input === radius ? 'brush/' : 'simulation/') + input.id;

function syncControls() {
	for (const input of inputs) {
		const value = target?.parameters.find((field) => field.path === pathFor(input))?.value;
		input.disabled = !value;
		if (value?.kind === 'float') input.valueAsNumber = value.value;
		if (value?.kind === 'bool') input.checked = value.value;
	}
}

golden.observeTarget((active) => {
	if (active?.uuid !== target?.uuid) cancelStroke();
	target = active;
	syncControls();
});
golden.observeVisibility((visible) => {
	if (!visible) cancelStroke();
});

for (const input of inputs) {
	input.addEventListener('change', async () => {
		if (!target) return;
		const value =
			input.type === 'checkbox'
				? { kind: 'bool' as const, value: input.checked }
				: { kind: 'float' as const, value: input.valueAsNumber };
		try {
			await golden.edit(target.uuid, [{ path: pathFor(input), value }], 'Change Slime settings');
			status.textContent = hint;
		} catch (error) {
			syncControls();
			status.textContent = String(error);
		}
	});
}

new ResizeObserver(() => {
	const bounds = canvas.getBoundingClientRect();
	canvas.width = Math.max(1, Math.round(bounds.width * devicePixelRatio));
	canvas.height = Math.max(1, Math.round(bounds.height * devicePixelRatio));
	if (stroke) schedulePaint();
}).observe(canvas);

canvas.addEventListener('pointerdown', (event) => {
	if (!target || committing || stroke || event.button !== 0) return;
	event.preventDefault();
	stroke = {
		pointer: event.pointerId,
		target: target.uuid,
		radius: radius.valueAsNumber,
		points: []
	};
	canvas.setPointerCapture(event.pointerId);
	status.textContent = hint;
	collect(event);
});
canvas.addEventListener('pointermove', (event) => collect(event));
canvas.addEventListener('pointerup', (event) => {
	if (stroke?.pointer !== event.pointerId) return;
	collect(event, stroke.points.at(-1)?.[2]);
	void finishStroke();
});
canvas.addEventListener('pointercancel', (event) => {
	if (stroke?.pointer === event.pointerId) cancelStroke();
});
canvas.addEventListener('pointerleave', (event) => {
	if (stroke?.pointer === event.pointerId && !canvas.hasPointerCapture(event.pointerId)) {
		cancelStroke();
	}
});
window.addEventListener('blur', cancelStroke);

function collect(event: PointerEvent, releasePressure?: number) {
	if (stroke?.pointer !== event.pointerId) return;
	for (const point of pointerSamples(canvas, event, releasePressure)) {
		const last = stroke.points.at(-1);
		if (last && last.every((value, index) => value === point[index])) continue;
		if (stroke.points.length >= sampleLimit)
			stroke.points = stroke.points.filter((_, index) => index % 2 === 0);
		stroke.points.push(point);
	}
	schedulePaint();
}

function schedulePaint() {
	if (frame === 0) frame = requestAnimationFrame(paint);
}

function paint() {
	frame = 0;
	if (!stroke) return;
	const { width, height } = canvas;
	ctx.clearRect(0, 0, width, height);
	ctx.strokeStyle = ctx.fillStyle = '#9de779';
	ctx.lineCap = 'round';
	for (const [index, [x, y, pressure]] of stroke.points.entries()) {
		const radius = Math.max(
			0.5,
			stroke.radius * Math.min(width, height) * (0.25 + 0.75 * pressure)
		);
		ctx.lineWidth = 2 * radius;
		ctx.beginPath();
		if (index === 0) {
			ctx.arc(x * width, y * height, radius, 0, 2 * Math.PI);
			ctx.fill();
		} else {
			const [fromX, fromY] = stroke.points[index - 1];
			ctx.moveTo(fromX * width, fromY * height);
			ctx.lineTo(x * width, y * height);
			ctx.stroke();
		}
	}
}

function cancelStroke() {
	stroke = null;
	if (frame !== 0) cancelAnimationFrame(frame);
	frame = 0;
	ctx.clearRect(0, 0, canvas.width, canvas.height);
}

async function finishStroke() {
	if (!stroke) return;
	if (frame !== 0) cancelAnimationFrame(frame);
	paint();
	const { target, radius, points } = stroke;
	stroke = null;
	committing = true;
	try {
		await golden.appendRecord(target, 'seeds', {
			values: { radius: { kind: 'float', value: radius } },
			collections: {
				samples: points.map((point) => ({ values: { point: { kind: 'vec3', value: point } } }))
			}
		});
		status.textContent = hint;
	} catch (error) {
		status.textContent = String(error);
	} finally {
		committing = false;
		cancelStroke();
	}
}
