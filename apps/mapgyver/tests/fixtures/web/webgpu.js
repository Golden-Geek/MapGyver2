export async function webgpu(canvas, bits = 12) {
	const adapter = await navigator.gpu?.requestAdapter();
	if (!adapter) throw new Error('WebGPU adapter is unavailable');
	const device = await adapter.requestDevice();
	const context = canvas.getContext('webgpu');
	const format = navigator.gpu.getPreferredCanvasFormat();
	context.configure({ device, format, alphaMode: 'opaque' });

	const shader = device.createShaderModule({
		code: `
struct Frame {
	frame: u32,
	interaction: u32,
	width: u32,
	height: u32,
}
@group(0) @binding(0) var<uniform> frame: Frame;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
	let corners = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
	return vec4f(corners[index], 0, 1);
}

@fragment fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
	if (u32(pixel.y) < frame.height / 2u) {
		let bit = u32(pixel.x * ${bits}.0 / f32(frame.width));
		let value = f32((frame.frame >> bit) & 1u);
		return vec4f(value, value, value, 1);
	}
	let colors = array(vec3f(1, 0, 0), vec3f(0, 1, 0), vec3f(0, 0, 1), vec3f(1));
	return vec4f(colors[frame.interaction], 1);
}`
	});
	const pipeline = device.createRenderPipeline({
		layout: 'auto',
		vertex: { module: shader, entryPoint: 'vertex' },
		fragment: { module: shader, entryPoint: 'fragment', targets: [{ format }] }
	});
	const uniform = device.createBuffer({
		size: 16,
		usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST
	});
	const binding = device.createBindGroup({
		layout: pipeline.getBindGroupLayout(0),
		entries: [{ binding: 0, resource: { buffer: uniform } }]
	});
	const data = new Uint32Array(4);
	return (frame, interaction) => {
		data.set([frame, interaction, canvas.width, canvas.height]);
		device.queue.writeBuffer(uniform, 0, data);
		const encoder = device.createCommandEncoder();
		const pass = encoder.beginRenderPass({
			colorAttachments: [
				{
					view: context.getCurrentTexture().createView(),
					clearValue: [0, 0, 0, 1],
					loadOp: 'clear',
					storeOp: 'store'
				}
			]
		});
		pass.setPipeline(pipeline);
		pass.setBindGroup(0, binding);
		pass.draw(3);
		pass.end();
		device.queue.submit([encoder.finish()]);
	};
}
