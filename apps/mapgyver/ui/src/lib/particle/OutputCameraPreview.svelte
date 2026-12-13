<svelte:options namespace="svg" />

<script lang="ts">
	import type { WorkbenchSession } from 'golden_ui';
	import type { ParticleCameraPreview } from '../media/generated/ParticleCameraPreview';
	import { invokeMediaEdit } from '../media/operations';
	import {
		clamp,
		minus,
		outputCamera,
		plus,
		project,
		scale,
		segment,
		smooth,
		type V3,
		type View
	} from './geometry';
	import { children, shapeWires, type SpatialObject, type Wire } from './scene';

	let { session, object, view, aspect, pathRange } = $props<{
		session: WorkbenchSession;
		object: SpatialObject;
		view: View;
		aspect: number;
		pathRange: number;
	}>();
	const id = $derived(object.node.uuid);
	const enabled = $derived.by(() => {
		const folder = children(session, object.node).find((node) => node.decl_id === 'animation');
		return folder ? session.isNodeEnabledInHierarchy(folder.node_id) : false;
	});

	type Sample = { preview: ParticleCameraPreview; at: number };
	let sample = $state.raw<Sample | null>(null);
	let frameTime = $state(0);
	function moving(preview: ParticleCameraPreview) {
		return (
			preview.fade < 0 || [...preview.speed, ...preview.initial_speed].some((speed) => speed !== 0)
		);
	}
	const animate = $derived(
		sample != null && (moving(sample.preview) || sample.preview.history.length > 1)
	);
	$effect(() => {
		const camera = id;
		const active = enabled;
		if (session.status !== 'connected') {
			sample = null;
			return;
		}
		let cancelled = false;
		let timer: ReturnType<typeof setTimeout>;
		async function poll() {
			const start = performance.now();
			let next = 80;
			try {
				const result = await invokeMediaEdit(session, { kind: 'InspectParticleCamera', camera });
				if (cancelled || result.kind !== 'ParticleCamera') return;
				if (!result.preview) {
					sample = null;
					if (!active) next = 0;
				} else {
					// During a dev restart, the live frontend may outpace the backend.
					// Older non-null previews were active and did not report initial velocity.
					const preview: ParticleCameraPreview = {
						...result.preview,
						active: result.preview.active ?? true,
						initial_speed: result.preview.initial_speed ?? [0, 0, 0]
					};
					const at = (start + performance.now()) / 2;
					sample = { preview, at };
					if (!moving(preview)) next = 180;
				}
			} catch {
				// Resyncs and project changes cancel read-only operations.
			} finally {
				if (!cancelled && next) timer = setTimeout(poll, next);
			}
		}
		void poll();
		return () => {
			cancelled = true;
			clearTimeout(timer);
		};
	});
	$effect(() => {
		if (!animate) return;
		let frame = requestAnimationFrame(function tick(now) {
			frameTime = now;
			frame = requestAnimationFrame(tick);
		});
		return () => cancelAnimationFrame(frame);
	});

	function poseAt({ phase, speed, initial_speed, fade }: ParticleCameraPreview, elapsed: number) {
		let amount = elapsed;
		let drift = 0;
		if (fade < 0) {
			const u = Math.min(1, elapsed / -fade);
			amount = (1 - u) ** 2 * (1 + 2 * u);
			const duration = Math.min(-fade, 0.25 / Math.max(...initial_speed.map(Math.abs)));
			const t = Math.min(elapsed, duration);
			drift = t * (1 - t / duration) ** 2;
		} else if (fade > 0) {
			const t = Math.min(elapsed, fade);
			const u = t / fade;
			const ramp = t * u * u * (1 - 0.5 * u);
			amount = ramp + (elapsed - t);
			drift = t - ramp;
		}
		const angle = (axis: 0 | 1 | 2) => {
			const offset = phase[axis] ?? 0;
			const travel = fade < 0 ? offset * amount : offset + (speed[axis] ?? 0) * amount;
			return object.cameraAngles![axis] + 360 * ((travel + (initial_speed[axis] ?? 0) * drift) % 1);
		};
		return outputCamera(object.position, object.cameraTarget!, angle(0), angle(1), angle(2));
	}

	function wire([a, b]: Wire) {
		const line = segment(view, a, b);
		if (!line) return '';
		return `M${line[0][0].toFixed(2)},${line[0][1].toFixed(2)}L${line[1][0].toFixed(2)},${line[1][1].toFixed(2)}`;
	}

	function trail(a: V3, b: V3, fraction: number, strength: number) {
		if (Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) < 0.00001) return [];
		const path = wire([a, b]);
		const opacity = strength * (1 - smooth(clamp(fraction, 0, 1)));
		return path && opacity > 0.002 ? [{ path, opacity }] : [];
	}

	const guide = $derived.by(() => {
		if (!sample || !object.cameraTarget || !object.cameraAngles) return null;
		const { preview, at } = sample;
		const age = Math.max(0, (frameTime - at) / 1000);
		const elapsed = preview.elapsed + Math.min(age, 0.3);
		const pose = poseAt(preview, elapsed);
		const history = preview.history.flatMap(({ position, age: observedAge }, i, points) => {
			const next = points[i + 1];
			if (!next || next.age + age >= pathRange) return [];
			const older = observedAge + age;
			const newer = next.age + age;
			const start =
				older <= pathRange
					? position
					: plus(
							next.position,
							scale(minus(position, next.position), (pathRange - newer) / (older - newer))
						);
			return trail(
				start,
				next.position,
				(Math.min(pathRange, older) + newer) / (2 * pathRange),
				0.9
			);
		});
		const active = preview.active && (preview.fade >= 0 || elapsed < -preview.fade);
		const horizon = preview.fade < 0 ? clamp(-preview.fade - elapsed, 0, pathRange) : pathRange;
		const future = [];
		if (active && moving(preview) && horizon > 0) {
			const rate = Math.max(...[...preview.speed, ...preview.initial_speed].map(Math.abs));
			const segments = clamp(Math.ceil(64 * horizon * rate), 48, 128);
			let previous = pose.eye;
			for (let i = 1; i <= segments; i++) {
				const fraction = i / segments;
				const point = poseAt(preview, elapsed + fraction * horizon).eye;
				future.push(...trail(previous, point, (i - 0.5) / segments, 0.9));
				previous = point;
			}
		}
		return {
			history,
			future,
			gizmo: active
				? shapeWires({ ...object, cameraPose: pose }, aspect)
						.map(wire)
						.join(' ')
				: null,
			at: active ? project(view, pose.eye) : null
		};
	});
</script>

{#if guide}
	<g class="animated-camera">
		{#each guide.future as { path, opacity }}
			<path class="trail future" data-particle-camera-trail="future" d={path} {opacity} />
		{/each}
		{#each guide.history as { path, opacity }}
			<path class="trail history" data-particle-camera-trail="history" d={path} {opacity} />
		{/each}
		{#if guide.gizmo !== null}<path
				class="gizmo"
				data-particle-animated-camera
				d={guide.gizmo} />{/if}
		{#if guide.at}<circle cx={guide.at[0]} cy={guide.at[1]} r="3" />{/if}
	</g>
{/if}

<style>
	.animated-camera {
		pointer-events: none;
		color: #99e2ff;
	}
	path {
		fill: none;
		stroke: currentColor;
		stroke-linecap: round;
	}
	.trail {
		stroke-width: 2;
	}
	.history {
		color: #e6b3ff;
		stroke-width: 2.75;
	}
	.gizmo {
		stroke-width: 1.5;
	}
	circle {
		fill: currentColor;
		stroke: #1b2940;
		stroke-width: 1;
	}
</style>
