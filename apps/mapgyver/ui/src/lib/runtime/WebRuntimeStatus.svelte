<script lang="ts">
	import { appState } from 'golden_ui';
	import { MEDIA_NAMESPACE, WEB_RUNTIME_STATUS_OPERATION } from '../media/generated/constants';
	import type { WebRuntimeStatus } from '../media/generated/WebRuntimeStatus';

	let status = $state<WebRuntimeStatus>({ kind: 'Idle' });
	const percent = $derived(
		status.kind === 'Downloading' ? Math.floor((100 * status.received) / status.total) : 0
	);
	const label = $derived.by(() => {
		switch (status.kind) {
			case 'Downloading':
				return `Downloading Web runtime (${percent}%)`;
			case 'Installing':
				return 'Installing Web runtime';
			case 'Unavailable':
				return 'Web runtime unavailable';
			default:
				return '';
		}
	});
	$effect(() => {
		const session = appState.session;
		status = { kind: 'Idle' };
		if (!session || session.status !== 'connected') return;
		let disposed = false;
		let timer: ReturnType<typeof setTimeout>;
		async function poll() {
			try {
				const next = (await session!.invokeAppOperation(
					{
						kind: 'invokeAppOperation',
						namespace: MEDIA_NAMESPACE,
						operation: WEB_RUNTIME_STATUS_OPERATION,
						payload: {}
					},
					undefined,
					{ activity: 'background' }
				)) as WebRuntimeStatus;
				if (!disposed) status = next;
			} catch {
				// The session can be between snapshots or reconnecting.
			} finally {
				if (!disposed) timer = setTimeout(poll, 750);
			}
		}
		void poll();
		return () => {
			disposed = true;
			clearTimeout(timer);
		};
	});
</script>

{#if label}
	<span class="web-runtime-status" title={status.kind === 'Unavailable' ? status.message : label}>
		{label}
	</span>
{/if}

<style>
	.web-runtime-status {
		flex: 0 0 auto;
		white-space: nowrap;
	}
</style>
