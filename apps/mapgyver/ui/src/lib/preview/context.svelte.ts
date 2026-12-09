import { getContext, setContext } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import { listen } from '@tauri-apps/api/event';
import { hasNativePresentation } from 'golden_ui/host/desktop';
import { createPreviewSession, createDesktopPreviewTransport } from 'golden_video_ui';
import type { PreviewStatus } from './generated/PreviewStatus';
import { PREVIEW_INSTALLATION_EVENT, PREVIEW_STATUS_EVENT } from './generated/constants';
import { previewKey } from './identity';

const key = Symbol('mapgyver-preview');

export function providePreview(thumbnailsEnabled: () => boolean = () => true) {
	const session = createPreviewSession(createDesktopPreviewTransport());
	const statuses = new SvelteMap<string, PreviewStatus>();
	const state = $state({ transparent: false, statusReceivedAt: 0 });
	const owner = {
		session,
		statuses,
		state,
		thumbnailsEnabled,
		mount() {
			let stopped = false;
			let unlisten: (() => void) | undefined;
			let unlistenInstallation: (() => void) | undefined;
			const unsubscribe = session.subscribe((value) => {
				state.transparent = value.presentedViews.length > 0;
			});
			if (hasNativePresentation()) {
				void listen(PREVIEW_INSTALLATION_EVENT, () => session.installationChanged())
					.then((dispose) => {
						if (stopped) dispose();
						else unlistenInstallation = dispose;
					})
					.catch(() => {
						// Status polling still covers a missing or delayed notification.
					});
				void listen<PreviewStatus[]>(PREVIEW_STATUS_EVENT, (event) => {
					state.statusReceivedAt = performance.now();
					statuses.clear();
					for (const status of event.payload) statuses.set(previewKey(status.source), status);
				})
					.then((dispose) => {
						if (stopped) dispose();
						else {
							unlisten = dispose;
							void session.connect();
						}
					})
					.catch(() => {
						state.transparent = false;
					});
			} else {
				void session.connect();
			}
			return () => {
				stopped = true;
				unsubscribe();
				unlisten?.();
				unlistenInstallation?.();
				void session.dispose();
			};
		}
	};
	setContext(key, owner);
	return owner;
}

export const usePreview = () => getContext<ReturnType<typeof providePreview>>(key);
