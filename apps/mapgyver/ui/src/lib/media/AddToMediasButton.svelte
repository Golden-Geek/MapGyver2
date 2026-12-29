<script lang="ts">
	import { appState, IconButton } from 'golden_ui';
	import addIcon from 'golden_ui/style/icons/add.svg';
	import { useDocumentSelection } from '../selection.svelte';
	import { loadLibraryShader, type ShaderSelection } from '../shader/library';
	import { canImportMedia, captureMediaImport } from './file-drop';
	import type { MediaEdit } from './generated/MediaEdit';
	import { invokeMediaEdit } from './operations';

	const { name, source }: { name: string; source: { path: string } | ShaderSelection } = $props();
	const selection = useDocumentSelection();
	let pending = $state(false);

	async function add() {
		const context = captureMediaImport();
		if (!context || pending) return;
		const { session, current } = context;
		const selectCreated = selection.capture();
		const label = name;
		pending = true;
		try {
			let edit: MediaEdit;
			if ('path' in source) {
				edit = { kind: 'DropMediaFile', path: source.path, target: null };
			} else {
				try {
					const shader = await loadLibraryShader(source);
					edit = { kind: 'ImportLibraryShader', shader, folder: null };
				} catch (error) {
					if (current()) session.appendUiLogRecord('error', 'Medias', String(error));
					return;
				}
			}
			if (!current()) return;
			const result = await invokeMediaEdit(session, edit);
			if (current() && result.kind === 'Created') {
				selectCreated(result.reference.media);
				session.appendUiLogRecord('success', 'Medias', `Added ${label} to Medias`);
			}
		} catch {
			// Workbench reports failed authoring operations.
		} finally {
			pending = false;
		}
	}
</script>

<IconButton
	icon={addIcon}
	label={`Add ${name} to Medias`}
	title={pending ? 'Importing…' : 'Add to Medias'}
	aria-busy={pending}
	disabled={pending || !canImportMedia(appState.session)}
	onclick={() => void add()} />
