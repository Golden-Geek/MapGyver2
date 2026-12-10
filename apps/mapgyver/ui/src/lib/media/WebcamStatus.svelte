<script lang="ts">
	import { IconButton, type WorkbenchSession } from 'golden_ui';
	import reloadIcon from 'golden_ui/style/icons/reset.svg';
	import type { ChannelReference } from './generated/ChannelReference';
	import type { WebcamCatalog } from './generated/WebcamCatalog';
	import { invokeMediaEdit } from './operations';

	let {
		session,
		reference,
		device,
		busy
	}: {
		session: WorkbenchSession;
		reference: ChannelReference;
		device: string | null;
		busy: boolean;
	} = $props();
	let catalog = $state.raw<WebcamCatalog>();
	let catalogDevice = $state<string | null>();
	let error = $state('');
	let refresh = $state(0);
	const current = $derived(catalogDevice === device ? catalog : undefined);

	$effect(() => {
		const selectedDevice = device;
		const currentSession = session;
		const target = reference;
		const request = refresh;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		async function read(force = false) {
			try {
				const result = await invokeMediaEdit(currentSession, {
					kind: 'InspectWebcam',
					reference: target,
					refresh: force
				});
				if (stopped) return;
				if (result.kind === 'WebcamCatalog') {
					catalogDevice = selectedDevice;
					catalog = result.catalog;
					error = '';
				}
			} catch (cause) {
				if (!stopped) error = String(cause);
			}
			if (!stopped && catalog?.supported !== false)
				timer = setTimeout(read, catalog?.loading ? 400 : 2000);
		}
		void read(request > 0 && request !== handledRefresh);
		handledRefresh = request;
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
	let handledRefresh = 0;
</script>

{#if catalog?.supported !== false}
	<IconButton
		icon={reloadIcon}
		label="Refresh cameras"
		disabled={busy || current?.loading}
		onclick={() => refresh++} />
{/if}
{#if error || current?.message}
	<p role="status">{error || current?.message}</p>
{:else if current?.active_mode}
	{@const mode = current.active_mode}
	<p role="status">
		Capturing {mode.width} × {mode.height} · {Number(
			(mode.fps_numerator / mode.fps_denominator).toFixed(2)
		)} fps · {mode.format}
	</p>
{/if}

<style>
	p {
		margin: 0;
		font-size: 0.75rem;
	}
</style>
