<script lang="ts">
	import { onMount } from 'svelte';
	import { on } from 'svelte/events';
	import type { WorkbenchSession } from 'golden_ui';
	import type { WebButton, WebInput } from 'golden_video_ui';
	import type { ChannelReference } from './generated/ChannelReference';
	import { MEDIA_NAMESPACE } from './generated/constants';

	let { session, reference }: { session: WorkbenchSession; reference: ChannelReference } = $props();
	let surface: HTMLTextAreaElement;
	let error = $state<string | null>(null);

	const buttons: readonly [number, WebButton][] = [
		[1, 'left'],
		[4, 'middle'],
		[2, 'right']
	];
	const modifiers = (event: MouseEvent | KeyboardEvent) => ({
		shift: event.shiftKey,
		control: event.ctrlKey,
		alt: event.altKey,
		meta: event.metaKey
	});

	onMount(() => {
		const connection = session;
		const channel = reference;
		const generation = connection.projectGeneration;
		const bytes = crypto.getRandomValues(new Uint8Array(16));
		const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
		const sender = hex.replace(/^(........)(....)(....)(....)(............)$/, '$1-$2-$3-$4-$5');
		const current = () =>
			connection.status === 'connected' &&
			connection.projectGeneration === generation &&
			!connection.loading.visible;
		let pending: WebInput[] = [];
		let timer = 0;
		let sending = false;
		let focused = false;
		let closed = false;
		let activePointer: number | undefined;
		const held = new Map<WebButton, number>();
		let click: { button: WebButton; x: number; y: number; at: number } | undefined;

		async function flush() {
			timer = 0;
			if (!current()) {
				pending = [];
				return;
			}
			sending = true;
			const inputs = pending.splice(0, 8);
			try {
				await connection.invokeAppOperation(
					{
						kind: 'invokeAppOperation',
						namespace: MEDIA_NAMESPACE,
						operation: 'webInput',
						payload: { reference: channel, sender, inputs }
					},
					undefined,
					{ activity: 'background' }
				);
				if (!closed) error = null;
			} catch (cause) {
				pending = [];
				if (!closed && current()) {
					error = cause instanceof Error ? cause.message : String(cause);
					surface.blur();
				}
			} finally {
				sending = false;
				if (pending.length) schedule();
			}
		}

		function schedule() {
			if (!sending && !timer) timer = window.setTimeout(() => void flush(), 8);
		}

		function enqueue(input: WebInput) {
			const previous = pending.at(-1);
			if (input.kind === 'move' && previous?.kind === 'move' && !previous.leaving) pending.pop();
			if (pending.length === 64) {
				pending = [];
				surface.blur();
				return;
			}
			pending.push(input);
			schedule();
		}

		function position(event: MouseEvent): [number, number] {
			const bounds = surface.getBoundingClientRect();
			const clamp = (value: number) => Math.max(0, Math.min(1, value));
			return [
				clamp((event.clientX - bounds.left) / Math.max(1, bounds.width)),
				clamp((event.clientY - bounds.top) / Math.max(1, bounds.height))
			];
		}

		function pointer(event: PointerEvent) {
			if (!event.isPrimary || (activePointer !== undefined && activePointer !== event.pointerId))
				return;
			if (event.type === 'pointerdown') {
				event.preventDefault();
				surface.focus({ preventScroll: true });
				activePointer = event.pointerId;
				surface.setPointerCapture(event.pointerId);
			}
			const point = position(event);
			const keys = modifiers(event);
			if (event.type === 'pointermove' || event.type === 'pointerleave')
				enqueue({
					kind: 'move',
					position: point,
					leaving: event.type === 'pointerleave',
					modifiers: keys
				});
			for (const [mask, button] of buttons) {
				const down = (event.buttons & mask) !== 0;
				const previous = held.get(button);
				if (down === (previous !== undefined)) continue;
				if (down && activePointer === undefined) continue;
				let count = previous ?? 1;
				if (down) {
					if (
						click?.button === button &&
						event.timeStamp - click.at <= 500 &&
						Math.hypot(event.clientX - click.x, event.clientY - click.y) <= 4
					) {
						count = 2;
						click = undefined;
					}
					held.set(button, count);
				} else {
					held.delete(button);
					if (count === 1)
						click = { button, x: event.clientX, y: event.clientY, at: event.timeStamp };
				}
				enqueue({ kind: 'button', button, down, count, position: point, modifiers: keys });
			}
			if (event.buttons === 0) activePointer = undefined;
		}

		function release() {
			if (!focused) return;
			focused = false;
			const id = activePointer;
			activePointer = undefined;
			if (id !== undefined && surface.hasPointerCapture(id)) surface.releasePointerCapture(id);
			held.clear();
			click = undefined;
			surface.value = '';
			enqueue({ kind: 'focus', focused: false });
		}

		function key(event: KeyboardEvent) {
			event.stopPropagation();
			if (event.isComposing || event.keyCode === 229) return;
			const down = event.type === 'keydown';
			const text =
				Array.from(event.key).length === 1 &&
				!event.metaKey &&
				((!event.ctrlKey && !event.altKey) || event.getModifierState('AltGraph'));
			const paste = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'v';
			if (!down || (!text && !paste && event.key !== 'Dead' && event.key !== 'Process'))
				event.preventDefault();
			if (event.keyCode || event.code)
				enqueue({
					kind: 'key',
					windows_code: event.keyCode,
					code: event.code || undefined,
					key: event.key || undefined,
					modifiers: modifiers(event),
					down,
					repeat: event.repeat
				});
		}

		function text(input: string) {
			// Stay below the byte limit of one browser command, including surrogate pairs.
			const points = Array.from(input);
			for (let offset = 0; offset < points.length; offset += 2048)
				enqueue({ kind: 'text', text: points.slice(offset, offset + 2048).join('') });
			surface.value = '';
		}

		const listeners = [
			on(surface, 'focus', () => {
				focused = true;
				enqueue({ kind: 'focus', focused: true });
			}),
			on(surface, 'blur', release),
			on(window, 'blur', () => surface.blur()),
			on(surface, 'pointerdown', pointer),
			on(surface, 'pointermove', pointer),
			on(surface, 'pointerup', pointer),
			on(surface, 'pointerleave', pointer),
			on(surface, 'pointercancel', () => surface.blur()),
			on(surface, 'lostpointercapture', () => {
				if (activePointer !== undefined) surface.blur();
			}),
			on(surface, 'contextmenu', (event) => event.preventDefault()),
			on(surface, 'auxclick', (event) => event.preventDefault()),
			on(
				surface,
				'wheel',
				(event) => {
					event.preventDefault();
					const factor =
						event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? surface.clientHeight : 1;
					const delta = (value: number) =>
						Math.round(Math.max(-32768, Math.min(32767, value * factor)));
					enqueue({
						kind: 'wheel',
						position: position(event),
						modifiers: modifiers(event),
						delta: [delta(event.deltaX), delta(event.deltaY)]
					});
				},
				{ passive: false }
			),
			on(surface, 'keydown', key),
			on(surface, 'keyup', key),
			on(surface, 'input', (event) => {
				if (event instanceof InputEvent && !event.isComposing) text(surface.value);
			}),
			on(surface, 'compositionend', () => text(surface.value))
		];
		const heartbeat = window.setInterval(() => {
			if (focused && current()) schedule();
		}, 1500);
		return () => {
			release();
			closed = true;
			listeners.forEach((stop) => stop());
			window.clearInterval(heartbeat);
		};
	});
</script>

<textarea
	bind:this={surface}
	aria-label="Interact with webpage"
	autocomplete="off"
	autocapitalize="off"
	spellcheck="false"
	data-native-preview-input-exclude></textarea>
{#if error}<p class="editor-error" role="status">{error}</p>{/if}

<style>
	textarea {
		position: absolute;
		inset: 0;
		box-sizing: border-box;
		width: 100%;
		height: 100%;
		margin: 0;
		padding: 0;
		resize: none;
		border: 0;
		background: transparent;
		color: transparent;
		caret-color: transparent;
		cursor: default;
		touch-action: none;
	}
	textarea:focus-visible {
		outline: 1px solid var(--gc-color-accent);
		outline-offset: -1px;
	}
	.editor-error {
		position: absolute;
		inset: auto 0 0;
		pointer-events: none;
	}
</style>
