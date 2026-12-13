<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';

	const { name, path, root }: { name: string; path: string; root: string } = $props();
	const panel = usePanelVisibility();
	const kind = $derived(
		/\.(mp4|mov|mkv|m4v|webm|avi|mpe?g|ts|m2ts|wmv)$/i.test(name)
			? 'video'
			: /\.(glsl|frag|fs|isf|shadertoy\.json)$/i.test(name)
				? 'shader'
				: null
	);
	let fraction = 0;
	let pending: (() => void) | undefined;
	let hover = $state<string | null>(null);
	let preview = $state<string>();

	function track(event: PointerEvent) {
		const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
		fraction = Math.min(
			1,
			Math.max(0, (event.clientX - bounds.left) / Math.max(1, bounds.width - 1))
		);
		pending?.();
	}

	function enter(event: PointerEvent) {
		if (!panel.visible || event.pointerType === 'touch' || event.buttons) return;
		track(event);
		hover = crypto.randomUUID();
	}

	function leave() {
		hover = null;
	}

	$effect(() => {
		if (!panel.visible) leave();
	});

	$effect(() => {
		const id = hover;
		const type = kind;
		const source = { root, path };
		if (!id || !type || !panel.visible) return;
		const hoverId = id;
		let cancelled = false;
		let image: string | undefined;
		let timer: ReturnType<typeof setTimeout>;
		let running = false;
		let requested = -1;

		async function redraw() {
			running = true;
			requested = fraction;
			try {
				const bytes = await invoke<ArrayBuffer>(
					type === 'video'
						? 'plugin:mapgyver-file-preview|video_frame'
						: 'plugin:mapgyver-file-preview|shader_frame',
					type === 'video' ? { ...source, fraction: requested } : { ...source, hover: hoverId }
				);
				if (cancelled) return;
				if (image) URL.revokeObjectURL(image);
				image = URL.createObjectURL(
					new Blob([bytes], { type: type === 'video' ? 'image/png' : 'image/jpeg' })
				);
				preview = image;
				if (type === 'shader') timer = setTimeout(() => void redraw(), 66);
			} catch {
				// Unsupported inputs keep the Explorer's still thumbnail or file icon.
			} finally {
				running = false;
				if (cancelled && type === 'shader') stopShader(hoverId);
				if (!cancelled && type === 'video' && requested !== fraction) scheduleSeek();
			}
		}

		function scheduleSeek() {
			if (running || fraction === requested) return;
			clearTimeout(timer);
			timer = setTimeout(() => void redraw(), 60);
		}

		if (type === 'video') pending = scheduleSeek;
		timer = setTimeout(() => void redraw(), 100);
		return () => {
			cancelled = true;
			pending = undefined;
			clearTimeout(timer);
			if (type === 'shader' && !running && requested !== -1) stopShader(hoverId);
			if (image) URL.revokeObjectURL(image);
			preview = undefined;
		};
	});

	function stopShader(hover: string) {
		void invoke('plugin:mapgyver-file-preview|stop_shader', { hover }).catch(() => {});
	}
</script>

{#if kind}
	<span
		class="file-hover"
		data-file-hover-kind={kind}
		onpointerenter={enter}
		onpointermove={track}
		onpointerleave={leave}
		onpointerdown={leave}
		onpointercancel={leave}
		aria-hidden="true">
		{#if preview}<img src={preview} alt="" draggable="false" />{/if}
	</span>
{/if}

<style>
	.file-hover {
		position: absolute;
		inset: 0;
	}
	.file-hover img {
		display: block;
		inline-size: 100%;
		block-size: 100%;
		object-fit: contain;
		background: #141414;
		pointer-events: none;
	}
</style>
