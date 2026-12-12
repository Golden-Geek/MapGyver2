import {
	connectExtensionPanel,
	type ExtensionPanelParameter,
	type ExtensionPanelTarget
} from 'golden_ui/extensions/panel';

type Point = [x: number, y: number, pressure: number];
type Color = [r: number, g: number, b: number, a: number];
type Brush = { radius: number; color: Color; wetness: number };
type Stroke = { pointer: number; target: string; brush: Brush; points: Point[] };

const golden = connectExtensionPanel();
const canvas = document.querySelector('canvas')!;
const ctx = canvas.getContext('2d')!;
const radius = document.querySelector<HTMLInputElement>('#radius')!;
const color = document.querySelector<HTMLInputElement>('#color')!;
const wetness = document.querySelector<HTMLInputElement>('#wetness')!;
const status = document.querySelector<HTMLElement>('#status')!;
const hint = status.textContent;
const sampleLimit = 1024;
let target: ExtensionPanelTarget | null = null;
let stroke: Stroke | null = null;
let committing = false;
let painted = 0;
let frame = 0;
const pendingBrush = new Map<string, ExtensionPanelParameter['value']>();

const unit = (value: number) => Math.min(1, Math.max(0, value));
const linear = (value: number) =>
	value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
const srgb = (value: number) =>
	value <= 0.0031308 ? value * 12.92 : 1.055 * value ** (1 / 2.4) - 0.055;
const toHex = ([r, g, b]: Color) =>
	'#' +
	[r, g, b]
		.map((component) =>
			Math.round(unit(srgb(component)) * 255)
				.toString(16)
				.padStart(2, '0')
		)
		.join('');

function readBrush(): Brush {
	const rgb = color.value
		.slice(1)
		.match(/../g)!
		.map((byte) => linear(parseInt(byte, 16) / 255));
	const stored = target?.parameters.find((field) => field.path === 'brush/color')?.value;
	return {
		radius: radius.valueAsNumber,
		color:
			stored?.kind === 'color' && color.value === toHex(stored.value)
				? stored.value
				: [rgb[0], rgb[1], rgb[2], stored?.kind === 'color' ? stored.value[3] : 1],
		wetness: wetness.valueAsNumber
	};
}

function syncBrush() {
	for (const input of [radius, color, wetness]) {
		const value = target?.parameters.find((field) => field.path === 'brush/' + input.id)?.value;
		input.disabled = !value;
		const pending = pendingBrush.get(input.id);
		if (pending) {
			if (JSON.stringify(value) !== JSON.stringify(pending)) continue;
			pendingBrush.delete(input.id);
		}
		if (value?.kind === 'float') input.valueAsNumber = value.value;
		if (value?.kind === 'color') input.value = toHex(value.value);
	}
}

golden.observeTarget((active) => {
	if (active?.uuid !== target?.uuid) {
		cancelStroke();
		pendingBrush.clear();
	}
	target = active;
	syncBrush();
});
golden.observeVisibility((visible) => {
	if (!visible && stroke) cancelStroke();
});

radius.addEventListener('change', () => void storeBrush('radius'));
color.addEventListener('change', () => void storeBrush('color'));
wetness.addEventListener('change', () => void storeBrush('wetness'));

async function storeBrush(field: keyof Brush) {
	if (!target) return;
	const brush = readBrush();
	const value: ExtensionPanelParameter['value'] =
		field === 'color'
			? { kind: 'color', value: brush.color }
			: { kind: 'float', value: brush[field] };
	pendingBrush.set(field, value);
	try {
		await golden.edit(target.uuid, [{ path: 'brush/' + field, value }], 'Change brush');
		status.textContent = hint;
	} catch (error) {
		if (pendingBrush.get(field) === value) {
			pendingBrush.delete(field);
			syncBrush();
		}
		status.textContent = String(error);
	}
}

function resize() {
	const bounds = canvas.getBoundingClientRect();
	const width = Math.max(1, Math.round(bounds.width * devicePixelRatio));
	const height = Math.max(1, Math.round(bounds.height * devicePixelRatio));
	if (canvas.width === width && canvas.height === height) return;
	canvas.width = width;
	canvas.height = height;
	painted = 0;
	schedulePaint();
}
new ResizeObserver(resize).observe(canvas);

canvas.addEventListener('pointerdown', (event) => {
	if (!target || committing || stroke || event.button !== 0) return;
	stroke = { pointer: event.pointerId, target: target.uuid, brush: readBrush(), points: [] };
	canvas.setPointerCapture(event.pointerId);
	status.textContent = hint;
	ctx.clearRect(0, 0, canvas.width, canvas.height);
	painted = 0;
	collect(event);
});
canvas.addEventListener('pointermove', (event) => {
	if (stroke?.pointer === event.pointerId) collect(event);
});
canvas.addEventListener('pointerup', (event) => {
	if (stroke?.pointer !== event.pointerId) return;
	collect(event, stroke.points.at(-1)?.[2]);
	void finishStroke();
});
canvas.addEventListener('pointercancel', (event) => {
	if (stroke?.pointer === event.pointerId) cancelStroke();
});
canvas.addEventListener('lostpointercapture', (event) => {
	if (stroke?.pointer === event.pointerId) cancelStroke();
});

function collect(event: PointerEvent, lastPressure?: number) {
	if (!stroke) return;
	const bounds = canvas.getBoundingClientRect();
	const batch = event.getCoalescedEvents?.();
	for (const sample of batch?.length ? batch : [event]) {
		const point: Point = [
			unit((sample.clientX - bounds.left) / bounds.width),
			unit((sample.clientY - bounds.top) / bounds.height),
			sample.pointerType === 'mouse' ? 1 : unit(lastPressure ?? sample.pressure)
		];
		const last = stroke.points.at(-1);
		if (last && last.every((value, index) => value === point[index])) continue;
		if (stroke.points.length >= sampleLimit) {
			stroke.points = stroke.points.filter((_, index) => index % 2 === 0);
			ctx.clearRect(0, 0, canvas.width, canvas.height);
			painted = 0;
		}
		stroke.points.push(point);
	}
	schedulePaint();
}

function schedulePaint() {
	if (frame === 0 && stroke) frame = requestAnimationFrame(paint);
}

function paint() {
	frame = 0;
	if (!stroke) return;
	const { width, height } = canvas;
	const { brush, points } = stroke;
	const short = Math.min(width, height);
	ctx.strokeStyle = ctx.fillStyle = toHex(brush.color);
	ctx.lineCap = 'round';
	for (; painted < points.length; painted++) {
		const [x, y, pressure] = points[painted];
		const thickness =
			2 * short * brush.radius * (0.25 + 0.75 * pressure) * (0.8 + 0.2 * brush.wetness);
		ctx.lineWidth = Math.max(1, thickness);
		ctx.globalAlpha = brush.color[3] * (0.1 + 0.72 * brush.wetness) * (0.4 + 0.6 * pressure);
		ctx.beginPath();
		if (painted === 0) {
			ctx.arc(x * width, y * height, ctx.lineWidth / 2, 0, 2 * Math.PI);
			ctx.fill();
		} else {
			const [fromX, fromY] = points[painted - 1];
			ctx.moveTo(fromX * width, fromY * height);
			ctx.lineTo(x * width, y * height);
			ctx.stroke();
		}
	}
	ctx.globalAlpha = 1;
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
	const { target, brush, points } = stroke;
	stroke = null;
	committing = true;
	try {
		await golden.appendRecord(target, 'strokes', {
			values: {
				radius: { kind: 'float', value: brush.radius },
				color: { kind: 'color', value: brush.color },
				wetness: { kind: 'float', value: brush.wetness }
			},
			collections: {
				samples: points.map((point) => ({ values: { point: { kind: 'vec3', value: point } } }))
			}
		});
		ctx.clearRect(0, 0, canvas.width, canvas.height);
		status.textContent = hint;
	} catch (error) {
		cancelStroke();
		status.textContent = String(error);
	} finally {
		committing = false;
	}
}
