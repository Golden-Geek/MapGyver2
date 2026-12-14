import { onDestroy } from 'svelte';
import { observeEditor } from 'golden_ui/store/editor-observation.svelte';
import { usePanelVisibility } from 'golden_ui/dockview/panel-visibility.svelte';
import { createEditorParameterProjection } from 'golden_ui/store/editor-parameter-projection.svelte';
import { projectMatrixWindow } from '../spatial/parameter-projection';
import { appState, type WorkbenchSession } from 'golden_ui';
import { hasDesktopHost } from 'golden_ui/host/desktop';
import { openProjectAssetDialog } from 'golden_ui/store/project-files.svelte';
import { MatrixController, matrixState } from './authoring';
import { chooseNewMediaSource } from '../media/choose-source';
import { invokeMediaEdit } from '../media/operations';
import { MEDIA_NAMESPACE, MATRIX_PLAYBACK_EVENT } from '../media/generated/constants';
import { usePreview } from '../preview/context.svelte';
import { previewKey } from '../preview/identity';
import { matrixFeedback } from './render-feedback';
import { useDocumentSelection } from '../selection.svelte';
import type { MatrixEditorQuery } from '../media/generated/MatrixEditorQuery';
import type { MatrixEdit } from '../media/generated/MatrixEdit';
export function createMatrixEditor(query: () => MatrixEditorQuery) {
	const panel = usePanelVisibility();
	const session = $derived(appState.session),
		view = $state(matrixState());
	const controller = new MatrixController<WorkbenchSession>(() => session, view, invokeMediaEdit);
	const preview = usePreview(),
		selection = useDocumentSelection();
	const projection = createEditorParameterProjection(() => session);
	const parameters = $derived(
		panel.visible && view.page ? projection.read(view.generation, view.page.at) : null
	);
	const bindings = $derived(
		new Map(view.page?.parameters.map((binding) => [binding.item, binding]) ?? [])
	);
	const window = $derived(
		controller.window && parameters && !view.interacting
			? projectMatrixWindow(controller.window, bindings, parameters)
			: controller.window
	);
	const observation = $derived.by(() => {
		if (!panel.visible || !window || session?.status !== 'connected' || session.loading.visible)
			return null;
		const reference = window.final_output.reference;
		const rendered = matrixFeedback(
			window,
			preview.statuses.get(previewKey({ kind: 'Channel', reference })),
			true
		);
		if (rendered?.mix) return rendered;
		const transport = matrixFeedback(
			window,
			preview.statuses.get(previewKey({ kind: 'MatrixPlayback', reference })),
			true
		);
		return transport ?? rendered;
	});
	observeEditor({
		query,
		topics: [MEDIA_NAMESPACE, MATRIX_PLAYBACK_EVENT],
		pending: () => view.pending,
		interacting: () => view.interacting,
		owners: () => (controller.window ? [controller.window.media] : []),
		refresh: (request, resolve) => controller.observe(request, resolve)
	});
	onDestroy(() => controller.dispose());
	return {
		view,
		controller,
		projection,
		async edit(intent: MatrixEdit) {
			const current = session;
			const select = selection.capture(),
				parent = window?.final_output.reference.channel;
			if (intent.kind === 'CreateCellAudio' && intent.file === null && hasDesktopHost()) {
				const project = current?.projectGeneration;
				const media = window?.media;
				const file = await openProjectAssetDialog({
					title: 'Choose Audio File',
					filterLabel: 'Audio'
				});
				if (
					session !== current ||
					current?.projectGeneration !== project ||
					current?.loading.visible ||
					window?.media !== media
				)
					return;
				intent = { ...intent, file: file?.path ?? null };
			}
			const result = await controller.edit(intent);
			if (
				result?.kind === 'MatrixMediaCreated' &&
				(intent.kind === 'CreateCellMedia' ||
					intent.kind === 'CreateCellMediaByType' ||
					intent.kind === 'DropSource') &&
				select(result.cell)
			) {
				controller.select({ kind: 'Layer', id: intent.layer }, intent.column, result.cell);
			}
			if (
				intent.kind === 'CreateCellAudio' &&
				result?.kind === 'MatrixCellPrepared' &&
				select(result.cell)
			) {
				controller.select({ kind: 'Layer', id: intent.layer }, intent.column, result.cell);
			}
			if (
				current &&
				result?.kind === 'MatrixMediaCreated' &&
				((intent.kind === 'CreateCellMedia' && ['Picture', 'Video'].includes(intent.media_kind)) ||
					(intent.kind === 'CreateCellMediaByType' &&
						['mapgyver.media.picture', 'mapgyver.media.video'].includes(intent.media_type)))
			)
				void chooseNewMediaSource(current, result.media);
			if (
				result?.kind === 'Changed' &&
				(intent.kind === 'RemoveItem' || intent.kind === 'RemoveColumn') &&
				parent
			) {
				if (select(parent)) controller.select(null, null, null);
			}
			return result;
		},
		get session() {
			return session;
		},
		get busy() {
			return controller.busy || session?.hasActiveEditSession === true;
		},
		get transportDisabled() {
			return controller.unavailable;
		},
		get matrixWindow() {
			return window;
		},
		get observation() {
			return observation;
		},
		get observationReceivedAt() {
			return preview.state.statusReceivedAt;
		}
	};
}
