<script lang="ts">
	import { onDestroy } from 'svelte';
	import { appState, type UiEditIntent, type UiNodeDto, type WorkbenchSession } from 'golden_ui';
	import {
		createLatestEditGestureState,
		LatestEditGesture
	} from 'golden_ui/store/latest-edit-gesture';
	import { createUiEditSession } from 'golden_ui/store/ui-intents';

	let { position, origin, buttons, duration }: Targets & { duration: number } = $props();
	type Point = { x: number; y: number };
	type Sample = { point: Point | null; mask: number };
	type PointerEdit = Sample & { origin: Point | null };
	type Targets = {
		position: UiNodeDto | null;
		origin: UiNodeDto | null;
		buttons: UiNodeDto | null;
	};
	type Drag = { initial: PointerEdit; buttons: UiNodeDto | null; lastMask: number | null };
	type PendingDrag = { targets: Targets; initial: PointerEdit; latest: PointerEdit };
	type Motion = { from: Point; target: Point; startedAt: number };
	let steering: { latest: PointerEdit; duration: number; motion: Motion | null } | null = null;
	let frame: number | null = null;
	let pending: PendingDrag | null = null;
	const state = $state(createLatestEditGestureState());
	const gesture = new LatestEditGesture<WorkbenchSession, Targets, Drag, PointerEdit, void>(
		() => appState.session,
		state,
		{
			group: (host, drag) => {
				const group = createUiEditSession('Steer shader', 'shader-pointer', host);
				const generation = host.snapshotGeneration;
				let resolveEnded!: () => void;
				const ended = new Promise<void>((resolve) => {
					resolveEnded = resolve;
				});
				// Let Undo and project changes retire a gesture even while its pointer is settling.
				const operation = host.editOperations.open({
					current: () => appState.session === host && host.snapshotGeneration === generation,
					build: () => ({
						finish: () => ended,
						cancel() {
							cancel();
							return ended;
						}
					})
				});
				return {
					get active() {
						return group.active;
					},
					async begin() {
						await operation?.ready;
						if (operation?.current) await group.begin();
					},
					async end() {
						try {
							// Also runs on capture loss, blur and when the focused shader changes.
							const target = drag.buttons;
							if (group.active && target && matches(host, target) && drag.lastMask !== 0)
								await host.sendIntent(buttonEdit(target.node_id, 0));
						} finally {
							await group.end().finally(() => {
								resolveEnded();
								if (operation?.current) void operation.confirm();
							});
						}
					}
				};
			},
			async move(host, targets, drag, sample) {
				// Deliver the press even if a quick click has already queued the release.
				if (targets.buttons && drag.lastMask === null && sample.mask !== drag.initial.mask)
					await writeSample(host, targets, drag, drag.initial);
				await writeSample(host, targets, drag, sample);
			},
			accepted: () => {},
			active: (active) => {
				if (!active) clearSteering();
			},
			finished: startPending
		}
	);
	let element: HTMLButtonElement;
	let pointer: number | null = null;
	const enabledPosition = $derived(position?.meta.enabled ? position : null);
	const enabledOrigin = $derived(origin?.meta.enabled ? origin : null);
	const enabledButtons = $derived(buttons?.meta.enabled ? buttons : null);
	const available = $derived(
		(enabledPosition || enabledButtons) &&
			appState.session?.status === 'connected' &&
			!appState.session.loading.visible
	);

	function matches(host: WorkbenchSession, target: UiNodeDto) {
		return host.getNodeData(target.node_id)?.uuid === target.uuid;
	}

	function pointEdit(node: number, { x, y }: Point): UiEditIntent {
		return {
			kind: 'setParam',
			node,
			value: { kind: 'vec2', value: [x, y] },
			behaviour: 'Coalesce'
		};
	}

	function buttonEdit(node: number, mask: number): UiEditIntent {
		return {
			kind: 'setParam',
			node,
			value: { kind: 'int', value: mask },
			behaviour: 'Coalesce'
		};
	}

	async function writeSample(
		host: WorkbenchSession,
		targets: Targets,
		drag: Drag,
		sample: PointerEdit
	) {
		const { position, origin, buttons } = targets;
		if ([position, origin, buttons].some((target) => target && !matches(host, target)))
			throw new Error('The shader pointer parameters changed');
		const edits: UiEditIntent[] = [];
		if (position && sample.point) edits.push(pointEdit(position.node_id, sample.point));
		if (origin && sample.origin && sample.mask & 1 && !(Number(drag.lastMask) & 1))
			edits.push(pointEdit(origin.node_id, sample.origin));
		if (buttons && sample.mask !== drag.lastMask)
			edits.push(buttonEdit(buttons.node_id, sample.mask));
		if (edits.length === 1) await host.sendIntent(edits[0]);
		if (edits.length > 1) await host.sendIntents(edits);
		drag.lastMask = sample.mask;
	}

	const clamp = (value: number) => Math.max(0, Math.min(1, value));
	function sample(event: PointerEvent): Sample {
		const bounds = element.getBoundingClientRect();
		return {
			mask: event.buttons & (enabledButtons ? 7 : 1),
			point:
				bounds.width && bounds.height
					? {
							x: clamp((event.clientX - bounds.left) / bounds.width),
							y: clamp((bounds.bottom - event.clientY) / bounds.height)
						}
					: null
		};
	}

	function down(event: PointerEvent) {
		// A new press for the same pointer also recovers a release missed outside the window.
		if (event.isPrimary && event.pointerId === pointer) cancel();
		if (
			!event.isPrimary ||
			event.button < 0 ||
			event.button > (enabledButtons ? 2 : 0) ||
			pointer !== null ||
			pending ||
			!available ||
			(appState.session?.hasActiveEditSession && !state.closing && !steering)
		)
			return;
		const targets = { position: enabledPosition, origin: enabledOrigin, buttons: enabledButtons };
		const press = sample(event);
		if (!press.mask) return;
		const initial = { ...press, origin: press.mask & 1 ? press.point : null };
		// A second click while settling takes ownership from the current eased position.
		if (steering) close();
		if (state.closing) pending = { targets, initial, latest: initial };
		else if (!start(targets, initial)) return;
		event.preventDefault();
		pointer = event.pointerId;
		element.setPointerCapture(pointer);
		element.focus({ preventScroll: true });
		if (!pending) publish();
	}

	function start(targets: Targets, initial: PointerEdit) {
		const host = appState.session;
		const position = targets.position && host?.getNodeData(targets.position.node_id);
		const current = position?.data.kind === 'parameter' ? position.data.param.value : null;
		const from = current?.kind === 'vec2' ? { x: current.value[0], y: current.value[1] } : null;
		const motion = duration > 0 ? retarget(from, initial.point, performance.now()) : null;
		if (
			!gesture.start(targets, {
				initial: { ...initial, point: motion?.from ?? initial.point },
				buttons: targets.buttons,
				lastMask: null
			})
		)
			return false;
		steering = { latest: initial, duration: targets.position ? duration : 0, motion };
		return true;
	}

	function startPending() {
		const next = pending;
		pending = null;
		if (!next) return;
		if (
			!available ||
			appState.session?.hasActiveEditSession ||
			!start(next.targets, next.initial)
		) {
			release();
			return;
		}
		steer(next.latest);
	}

	function queueSample(next: Sample) {
		const previous = pending?.latest ?? steering?.latest;
		const leftPressed = next.mask & 1 && !(Number(previous?.mask) & 1);
		const edit = { ...next, origin: leftPressed ? next.point : (previous?.origin ?? null) };
		if (pending) pending.latest = edit;
		else steer(edit);
	}

	function retarget(from: Point | null, target: Point | null, now: number): Motion | null {
		return from && target && (from.x !== target.x || from.y !== target.y)
			? { from, target, startedAt: now }
			: null;
	}

	function easedPoint(motion: Motion, duration: number, now: number): Point {
		const progress = clamp((now - motion.startedAt) / duration);
		if (progress === 1) return motion.target;
		const t = 1 - (1 - progress) ** 3;
		return {
			x: motion.from.x + (motion.target.x - motion.from.x) * t,
			y: motion.from.y + (motion.target.y - motion.from.y) * t
		};
	}

	function steer(next: PointerEdit) {
		if (!steering) return;
		const { motion, latest, duration } = steering;
		const now = performance.now();
		if (duration > 0 && (next.point?.x !== latest.point?.x || next.point?.y !== latest.point?.y)) {
			steering.motion = retarget(
				motion ? easedPoint(motion, duration, now) : latest.point,
				next.point,
				now
			);
		}
		steering.latest = next;
		publish(now);
	}

	function publish(now = performance.now()) {
		if (!steering) return;
		const { duration, motion, latest } = steering;
		if (motion && now - motion.startedAt >= duration) steering.motion = null;
		gesture.move({
			...latest,
			point: steering.motion ? easedPoint(steering.motion, duration, now) : latest.point
		});
		if (steering.motion && frame === null) {
			frame = requestAnimationFrame(() => {
				frame = null;
				publish();
			});
		} else if (!steering.motion && pointer === null) close();
	}

	function clearSteering() {
		if (frame !== null) cancelAnimationFrame(frame);
		frame = null;
		steering = null;
	}

	function close() {
		clearSteering();
		gesture.finish();
	}

	function move(event: PointerEvent) {
		if (event.pointerId !== pointer) return;
		const next = sample(event);
		queueSample(next);
		// Button chords can change through pointermove, including release of the final tracked button.
		if (!next.mask) finish();
	}

	function end(event: PointerEvent) {
		if (event.pointerId !== pointer) return;
		queueSample({ ...sample(event), mask: 0 });
		finish();
	}

	function finish() {
		release();
		if (!pending && !steering?.motion) close();
	}

	function release() {
		const id = pointer;
		pointer = null;
		if (id !== null && element.hasPointerCapture(id)) element.releasePointerCapture(id);
	}

	function cancel() {
		pending = null;
		release();
		if (steering) {
			clearSteering();
			gesture.stop();
		}
	}

	async function key(event: KeyboardEvent) {
		if (event.key === 'Escape' && (pointer !== null || steering || pending)) {
			event.preventDefault();
			cancel();
			return;
		}
		const host = appState.session;
		const target = enabledPosition;
		const value = target?.data.kind === 'parameter' ? target.data.param.value : null;
		if (
			!available ||
			!host ||
			host.hasActiveEditSession ||
			state.active ||
			!target ||
			value?.kind !== 'vec2'
		)
			return;
		const step = event.shiftKey ? 0.1 : 0.02;
		let [x, y] = value.value;
		switch (event.key) {
			case 'ArrowLeft':
				x -= step;
				break;
			case 'ArrowRight':
				x += step;
				break;
			case 'ArrowDown':
				y -= step;
				break;
			case 'ArrowUp':
				y += step;
				break;
			case 'Home':
				x = y = 0.5;
				break;
			default:
				return;
		}
		event.preventDefault();
		event.stopPropagation();
		try {
			await host.sendIntent(pointEdit(target.node_id, { x: clamp(x), y: clamp(y) }));
			state.error = '';
		} catch (cause) {
			state.error = String(cause);
		}
	}

	$effect(() => {
		gesture.observe();
		if (!available) cancel();
		else if (state.closing && !pending) cancel();
		else if (!state.active && !pending) release();
	});
	onDestroy(() => {
		cancel();
		gesture.dispose();
	});
</script>

<svelte:window onblur={cancel} onpointerupcapture={end} />
<button
	bind:this={element}
	type="button"
	class="steering"
	aria-label="Steer shader"
	title="Click, drag or use the arrow keys to steer"
	disabled={!available && !state.active}
	data-native-preview-input-exclude
	onpointerdown={down}
	onpointermove={move}
	onpointercancel={(event) => {
		if (event.pointerId === pointer) cancel();
	}}
	oncontextmenu={(event) => {
		if (enabledButtons) event.preventDefault();
	}}
	onlostpointercapture={(event) => {
		if (event.pointerId === pointer && !element.hasPointerCapture(event.pointerId)) cancel();
	}}
	onkeydown={key}>
	<span>Click or drag to steer</span>
</button>
{#if state.error}<p class="steering-error" role="status">{state.error}</p>{/if}

<style>
	.steering {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		padding: 0;
		border: 0;
		background: transparent;
		color: inherit;
		cursor: crosshair;
		touch-action: none;
	}
	.steering:focus-visible {
		outline: 1px solid var(--gc-color-accent);
		outline-offset: -1px;
	}
	.steering span,
	.steering-error {
		position: absolute;
		left: 0.4rem;
		bottom: 0.4rem;
		padding: 0.18rem 0.4rem;
		border-radius: 0.2rem;
		background: var(--gc-color-panel);
		font-size: 0.72rem;
		pointer-events: none;
	}
	.steering-error {
		bottom: 1.8rem;
	}
</style>
