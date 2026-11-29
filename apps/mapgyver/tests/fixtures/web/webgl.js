export function webgl(canvas, bits = 12) {
	const gl = canvas.getContext('webgl2', { alpha: false, antialias: false });
	if (!gl) throw new Error('WebGL 2 is unavailable');

	gl.enable(gl.SCISSOR_TEST);
	return (frame, interaction) => {
		const { drawingBufferWidth: width, drawingBufferHeight: height } = gl;
		const lower = Math.ceil(height / 2);
		gl.scissor(0, 0, width, lower);
		gl.clearColor(
			Number(interaction === 0 || interaction === 3),
			Number(interaction === 1 || interaction === 3),
			Number(interaction === 2 || interaction === 3),
			1
		);
		gl.clear(gl.COLOR_BUFFER_BIT);

		for (let bit = 0; bit < bits; bit++) {
			const left = Math.ceil((bit * width) / bits - 0.5);
			const right = Math.ceil(((bit + 1) * width) / bits - 0.5);
			const value = (frame >> bit) & 1;
			gl.scissor(left, lower, right - left, height - lower);
			gl.clearColor(value, value, value, 1);
			gl.clear(gl.COLOR_BUFFER_BIT);
		}
	};
}
