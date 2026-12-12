export type Point = [x: number, y: number, pressure: number];

export const unit = (value: number) => Math.min(1, Math.max(0, value));

export function pointerSamples(
	canvas: HTMLCanvasElement,
	event: PointerEvent,
	releasePressure?: number
): Point[] {
	const bounds = canvas.getBoundingClientRect();
	const batch = event.getCoalescedEvents?.();
	return (batch?.length ? batch : [event]).map((sample) => [
		unit((sample.clientX - bounds.left) / bounds.width),
		unit((sample.clientY - bounds.top) / bounds.height),
		sample.pointerType === 'mouse' ? 1 : unit(releasePressure ?? sample.pressure)
	]);
}
