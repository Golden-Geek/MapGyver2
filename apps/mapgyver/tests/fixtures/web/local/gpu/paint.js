export async function createPainter(canvas) {
	const adapter = await navigator.gpu?.requestAdapter();
	if (!adapter) throw new Error('WebGPU is unavailable');
	const device = await adapter.requestDevice();
	const context = canvas.getContext('webgpu');
	context.configure({ device, format: navigator.gpu.getPreferredCanvasFormat() });
	return ([r, g, b, a]) => {
		canvas.width = innerWidth;
		canvas.height = innerHeight;
		const commands = device.createCommandEncoder();
		commands
			.beginRenderPass({
				colorAttachments: [
					{
						view: context.getCurrentTexture().createView(),
						clearValue: { r, g, b, a },
						loadOp: 'clear',
						storeOp: 'store'
					}
				]
			})
			.end();
		device.queue.submit([commands.finish()]);
	};
}
