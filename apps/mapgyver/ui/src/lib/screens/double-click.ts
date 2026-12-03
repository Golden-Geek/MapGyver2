/** Match releases on the same control, including native preview's projected pointer events. */
export function createDoubleClick() {
	let last: { target: string | null; x: number; y: number; time: number } | null = null;
	return {
		release(target: string | null, event: PointerEvent, tolerance: number): boolean {
			const { clientX: x, clientY: y, timeStamp: time } = event;
			const double =
				last?.target === target &&
				time - last.time < 500 &&
				Math.hypot(x - last.x, y - last.y) < tolerance;
			last = double ? null : { target, x, y, time };
			return double;
		},
		clear() {
			last = null;
		}
	};
}
