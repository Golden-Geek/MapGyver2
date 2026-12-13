import { connectExtensionPanel } from 'golden_ui/extensions/panel';
import { pointerSamples, type Point } from 'golden_ui/extensions/viewport';

const connection = connectExtensionPanel();
const canvas = document.querySelector('canvas')!;
const error = document.querySelector<HTMLOutputElement>('#error')!;
const capacity = 32;
const headerBytes = 16;
const segmentBytes = 32;
type Segment = { sequence: number; from: Point; to: Point; radius: number };
let recent: Segment[] = [];
let target: string | undefined;
let pointer: number | undefined;
let previous: Point | undefined;
let radius = 0.028;
let sequence = 0;
let sent = 0;
let pending = false;
let visible = false;

connection.observeTarget((active) => {
	if (target !== active?.uuid) {
		target = active?.uuid;
		recent = [];
		pointer = previous = undefined;
	}
	const size = active?.parameters.find((field) => field.path === 'brush/radius')?.value;
	if (size?.kind === 'float') radius = size.value;
});
connection.observeVisibility((next) => {
	visible = next;
	if (!next) pointer = previous = undefined;
});

canvas.addEventListener('pointerdown', (event) => {
	if (!visible || !target || pointer !== undefined || event.button !== 0) return;
	pointer = event.pointerId;
	canvas.setPointerCapture(pointer);
	collect(event);
});
canvas.addEventListener('pointermove', (event) => collect(event));
canvas.addEventListener('pointerup', (event) => {
	collect(event, true);
	pointer = previous = undefined;
});
canvas.addEventListener('lostpointercapture', () => (pointer = previous = undefined));

function collect(event: PointerEvent, released = false) {
	if (event.pointerId !== pointer) return;
	for (const point of pointerSamples(canvas, event, released ? previous?.[2] : undefined)) {
		if (previous && point.every((value, index) => value === previous?.[index])) continue;
		recent.push({ sequence: ++sequence, from: previous ?? point, to: point, radius });
		previous = point;
	}
	if (recent.length > capacity) recent = recent.slice(-capacity);
	void send();
}

async function send() {
	if (pending || !visible || !target || sent === sequence || recent.length === 0) return;
	const data = new DataView(new ArrayBuffer(headerBytes + capacity * segmentBytes));
	data.setUint32(0, recent.length, true);
	data.setUint32(4, sequence, true);
	for (const [index, segment] of recent.entries()) {
		const offset = headerBytes + index * segmentBytes;
		const { from, to } = segment;
		const words = [from[0], from[1], to[0], to[1], segment.radius, to[2]];
		for (const [slot, word] of words.entries()) data.setFloat32(offset + slot * 4, word, true);
		data.setUint32(offset + 24, segment.sequence, true);
	}
	sent = sequence;
	pending = true;
	try {
		await connection.writeInput('brush', new Uint8Array(data.buffer));
		error.value = '';
	} catch (cause) {
		error.value = String(cause);
	} finally {
		pending = false;
		void send();
	}
}
