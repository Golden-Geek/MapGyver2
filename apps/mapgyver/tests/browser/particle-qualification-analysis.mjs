import assert from 'node:assert/strict';

// Nine control records, two host constants and the particle program's 256 float4 parameters.
export const poolBytes = (capacity) => (capacity + 9) * 64 + (2 + 256) * 16;
export const isEditorDraw = ({ view_target }) => view_target >= 2 ** 62 && view_target < 2 ** 63;
const tokenDevice = ({ device }) => `${device.runtime}:${device.generation}`;
const tokenKey = (token) => `${tokenDevice(token)}:${token.serial}`;
const distribution = (values) => {
	assert(values.length > 0);
	const sorted = [...values].sort((a, b) => a - b);
	return {
		count: values.length,
		median: sorted[Math.ceil(sorted.length * 0.5) - 1],
		p95: sorted[Math.ceil(sorted.length * 0.95) - 1],
		max: sorted.at(-1)
	};
};
const present = (outputs, type) =>
	outputs.some((output) => output.outcome === 'Accepted' && output[type]);

export function analyzeParticleQualification(logs, cohorts, poolsFrom) {
	for (const log of logs) {
		assert.equal(log[0]?.kind, 'capture');
		const end = log.at(-1);
		assert.equal(end?.kind, 'capture_end');
		assert.equal(end.summary.diagnostics.dropped_full, 0);
		assert.equal(end.summary.diagnostics.clock_failures, 0);
		assert.equal(end.summary.duration_limit, false);
		const final = log.findLast(({ kind }) => kind === 'snapshot');
		assert.equal(final?.native.initialized, false);
		assert.equal(final.allocations.owned_texel_bytes, 0);
	}
	const pools = poolsFrom(logs);
	assert(
		[...pools.values()].every(({ released }) => released),
		'no observed pool survives shutdown'
	);
	const rows = logs.flat();
	const events = rows.flatMap(({ event }) => (event ? [event] : []));
	const keyed = (type) =>
		Map.groupBy(
			events.flatMap((event) => (event[type]?.token ? [event[type]] : [])),
			({ token }) => tokenKey(token)
		);
	const procedures = keyed('Procedure');
	const outputs = keyed('Output');
	const schedules = keyed('Schedule');
	const cpus = keyed('FrameCpu');
	const gpus = keyed('Gpu');
	return cohorts.map(({ extent, count, storage, begin, end }) => {
		assert.equal(
			pools.get(storage)?.bytes,
			poolBytes(count),
			'native allocation equals admitted capacity'
		);
		assert.equal(tokenDevice(begin), tokenDevice(end), 'one live renderer per cohort');
		const gpuMs = [];
		const gpuRenderMs = [];
		const cpuMs = [];
		const ticks = new Set();
		const qpcs = [];
		const statuses = {};
		let fanout = 0;
		let qpcFrequency;
		for (const log of logs) {
			if (log.some(({ event }) => event?.Gpu && tokenKey(event.Gpu.token) === tokenKey(begin))) {
				assert(qpcFrequency === undefined);
				qpcFrequency = log[0].qpc_frequency;
			}
		}
		assert(qpcFrequency > 0);
		for (let serial = begin.serial; serial <= end.serial; serial++) {
			const key = tokenKey({ device: begin.device, serial });
			const passes = procedures.get(key) ?? [];
			const active = passes.filter(({ step_ns, reset }) => step_ns > 0 || reset);
			if (active.length === 0) continue;
			assert.equal(active.length, 1, 'one state update per content tick');
			assert.equal(active[0].storage, storage);
			assert.equal(active[0].presentation_only, false);
			assert.equal(active[0].reset, false, 'measurement excludes reset');
			const [schedule, ...other] = schedules.get(key) ?? [];
			assert(schedule && other.length === 0 && schedule.disposition === 'Submitted');
			const tick = `${schedule.cadence}:${schedule.frame_index}`;
			assert(!ticks.has(tick));
			ticks.add(tick);
			assert.equal(schedule.rate_numerator / schedule.rate_denominator, 60);
			const consumers = outputs.get(key) ?? [];
			if (!present(consumers, 'spout_image') || !present(consumers, 'window_present')) continue;
			fanout++;
			const [cpu] = cpus.get(key) ?? [];
			assert(cpu?.wall && cpu.wall.end >= cpu.wall.begin);
			cpuMs.push(((cpu.wall.end - cpu.wall.begin) * 1e3) / qpcFrequency);
			qpcs.push(cpu.wall.begin);
			const [gpu, ...rest] = gpus.get(key) ?? [];
			assert.equal(rest.length, 0);
			const status = gpu?.status ?? 'Missing';
			const name = typeof status === 'string' ? status : Object.keys(status)[0];
			statuses[name] = (statuses[name] ?? 0) + 1;
			if (status !== 'Valid') continue;
			assert(
				gpu.frequency > 0 &&
					gpu.end >= gpu.begin &&
					gpu.renderer_render_end >= gpu.renderer_inputs_end
			);
			gpuMs.push((Number(BigInt(gpu.end) - BigInt(gpu.begin)) * 1e3) / gpu.frequency);
			gpuRenderMs.push(
				(Number(BigInt(gpu.renderer_render_end) - BigInt(gpu.renderer_inputs_end)) * 1e3) /
					gpu.frequency
			);
		}
		assert(
			fanout >= 75,
			`accepted Preview + Screen advancing samples for ${extent.width}/${count}: ${fanout}`
		);
		assert(
			gpuMs.length >= 60 && gpuMs.length / fanout >= 0.5,
			'sufficient valid GPU timestamp coverage'
		);
		const snapshots = rows.filter(
			({ kind, qpc, native, allocations }) =>
				kind === 'snapshot' &&
				qpc >= qpcs[0] &&
				qpc <= qpcs.at(-1) &&
				native?.device?.runtime === begin.device.runtime &&
				native.device.generation === begin.device.generation &&
				allocations.outputs.some(
					({ allocation }) =>
						allocation.Spout?.descriptor.extent.width === extent.width &&
						allocation.Spout.descriptor.extent.height === extent.height
				)
		);
		assert(snapshots.length >= 2, 'memory scope has actual exact-size Screen snapshots');
		const max = (read) => Math.max(...snapshots.map(read));
		assert(
			snapshots.every(({ adapter_memory }) => adapter_memory?.local && adapter_memory?.nonlocal)
		);
		const seconds = (qpcs.at(-1) - qpcs[0]) / qpcFrequency;
		return {
			extent,
			count,
			observedSeconds: seconds,
			submittedSteps: ticks.size,
			acceptedFanout: fanout,
			acceptedHz: (fanout - 1) / seconds,
			frameCpuMs: distribution(cpuMs),
			frameGpuMs: distribution(gpuMs),
			renderPassGpuMs: distribution(gpuRenderMs),
			gpuStatus: statuses,
			memory: {
				samples: snapshots.length,
				poolPayloadBytes: pools.get(storage).bytes,
				ownedTexelHighBytes: max(({ allocations }) => allocations.owned_texel_bytes),
				dxgiLocalHighBytes: max(({ adapter_memory }) => adapter_memory.local.current_usage_bytes),
				dxgiNonLocalHighBytes: max(
					({ adapter_memory }) => adapter_memory.nonlocal.current_usage_bytes
				)
			}
		};
	});
}
