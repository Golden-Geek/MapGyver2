import { appState, type WorkbenchSession } from 'golden_ui';
import { hasDesktopHost } from 'golden_ui/host/desktop';
import { openProjectAssetDialog } from 'golden_ui/store/project-files.svelte';
import { invokeMediaEdit } from './operations';
import type { MediaEdit } from './generated/MediaEdit';

export const chooseSourceEvent = 'mapgyver.media.choose-file';

export async function chooseNewMediaSource(session: WorkbenchSession, media: string) {
	if (!hasDesktopHost()) return;
	const generation = session.projectGeneration;
	const current = () =>
		appState.session === session &&
		session.projectGeneration === generation &&
		session.status === 'connected' &&
		!session.loading.visible &&
		!session.hasActiveEditSession;
	const read = async (edit: Extract<MediaEdit, { kind: 'InspectChannels' | 'InspectChannel' }>) => {
		try {
			return await invokeMediaEdit(session, edit);
		} catch (error) {
			if (!(error instanceof DOMException) || error.name !== 'AbortError') throw error;
			// A newly attached Matrix Cell can replace the live graph snapshot just
			// after its receipt. Revalidate under the same project before retrying.
			if (current() && (await session.refreshSnapshotAfterCurrentSynchronization()) && current())
				return invokeMediaEdit(session, edit);
		}
	};
	if (!current()) return;
	try {
		const initial = await read({
			kind: 'InspectChannels',
			query: { media, start: 0, count: 1 }
		});
		if (!current() || initial?.kind !== 'Channels') return;
		const channel = initial.page.channels[0];
		const source = channel?.definition.source;
		if ((source?.kind !== 'Video' && source?.kind !== 'Picture') || source.file) return;
		const locator = await openProjectAssetDialog({
			title: source.kind === 'Video' ? 'Choose Video File' : 'Choose Picture File',
			filterLabel: source.kind === 'Video' ? 'Video' : 'Picture',
			allowedExtensions: source.kind === 'Picture' ? ['png', 'jpg', 'jpeg', 'webp'] : undefined
		});
		if (!locator || !current()) return;
		const latest = await read({
			kind: 'InspectChannel',
			reference: channel.reference
		});
		if (!current() || latest?.kind !== 'Channel') return;
		const active = latest.snapshot?.definition.source;
		if (active?.kind !== source.kind || active.file) return;
		await invokeMediaEdit(session, {
			kind: source.kind === 'Video' ? 'ConfigureVideoFile' : 'ConfigurePictureFile',
			reference: channel.reference,
			file: locator.path
		});
	} catch (error) {
		if (current()) console.error('Could not configure the new media file', error);
	}
}
