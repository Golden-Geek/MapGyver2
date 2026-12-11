<script lang="ts">
	import { dev } from '$app/env';
	import { onMount } from 'svelte';
	import { ApplicationRoot } from 'golden_ui';
	import { hasDesktopHost } from 'golden_ui/host/desktop';
	import { provideBrowserPreviews } from 'golden_video_ui';
	import { providePreview } from '../lib/preview/context.svelte';

	let { children } = $props();
	const developmentBackendPort = dev
		? Number(import.meta.env.VITE_GC_UI_BACKEND_PORT ?? 7011)
		: undefined;

	// Hot replacement of the workbench page may retire views but must not replace the
	// window's session while it still owns the native underlay and retirement covers.
	const browserPreviews = provideBrowserPreviews();
	const preview = providePreview(() => hasDesktopHost() || browserPreviews.mode !== 'disabled');
	onMount(() => preview.mount());
</script>

<ApplicationRoot expectedApplicationId="mapgyver" development={dev} {developmentBackendPort}>
	{@render children()}
</ApplicationRoot>
