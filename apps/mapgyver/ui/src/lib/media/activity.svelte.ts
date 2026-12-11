import { getContext, setContext, untrack } from 'svelte';
import { appState } from 'golden_ui';
import type { MediaActivitySnapshot } from './generated/MediaActivitySnapshot';
import type { MediaId } from './generated/MediaId';
import { MEDIA_ACTIVITY_OPERATION, MEDIA_NAMESPACE } from './generated/constants';

const key = Symbol('mapgyver-media-activity');
const empty: ReadonlySet<MediaId> = new Set();

/** Read once per visible outliner, independent of how many media rows it contains. */
export function provideMediaActivity(visible: () => boolean) {
	let live = $state.raw(empty);
	setContext(key, (media: MediaId) => live.has(media));
	$effect(() => {
		const session = appState.session;
		const generation = session?.snapshotGeneration;
		live = empty;
		if (!visible() || session?.status !== 'connected' || session.loading.visible) return;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		const current = () =>
			!stopped &&
			appState.session === session &&
			session.snapshotGeneration === generation &&
			session.status === 'connected' &&
			!session.loading.visible;

		async function poll() {
			try {
				const snapshot = (await session!.invokeAppOperation(
					{
						kind: 'invokeAppOperation',
						namespace: MEDIA_NAMESPACE,
						operation: MEDIA_ACTIVITY_OPERATION,
						payload: null
					},
					undefined,
					{ activity: 'background' }
				)) as MediaActivitySnapshot;
				if (
					current() &&
					(snapshot.live_media.length !== live.size ||
						snapshot.live_media.some((id) => !live.has(id)))
				)
					live = new Set(snapshot.live_media);
			} catch {
				if (current()) live = empty;
			}
			if (current()) timer = setTimeout(poll, 350);
		}
		untrack(() => void poll());
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
}

export const useMediaActivity = () => getContext<(media: MediaId) => boolean>(key);
