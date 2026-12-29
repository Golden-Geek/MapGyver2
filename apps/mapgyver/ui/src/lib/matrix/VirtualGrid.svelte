<script lang="ts">
	import {
		FileDropFeedback,
		IconButton,
		appState,
		beginNodeDrag,
		completeNodeDrop,
		previewNodeDrop,
		registerCommandHandler,
		selectOnPress,
		viewportContour,
		clearViewportSelection,
		type WorkbenchSession
	} from 'golden_ui';
	import SourceDropZone from '../media/SourceDropZone.svelte';
	import { matrixAssetDrop } from './file-drop';
	import type { MediaImport } from '../media/file-drop';
	import { matchesShaderDrag } from '../shader/library';
	import playIcon from 'golden_ui/style/icons/play.svg';
	import CellMediaProgress from './CellMediaProgress.svelte';
	import addIcon from 'golden_ui/style/icons/node/add.svg';
	import deleteIcon from 'golden_ui/style/icons/panels/close.svg';
	import warningIcon from 'golden_ui/style/icons/warning.svg';
	import arrowIcon from 'golden_ui/style/icons/arrow.svg';
	import emptyIcon from '../icons/empty-cell.svg';
	import { onMount, untrack } from 'svelte';
	import type { MatrixViewportSnapshot } from '../media/generated/MatrixViewportSnapshot';
	import type { MatrixCellSpanEnd } from '../media/generated/MatrixCellSpanEnd';
	import type { MatrixViewCell } from '../media/generated/MatrixViewCell';
	import type { MatrixViewport } from '../media/generated/MatrixViewport';
	import type { MatrixViewRow } from '../media/generated/MatrixViewRow';
	import type { ColumnSnapshot } from '../media/generated/ColumnSnapshot';
	import type { ColumnItemId } from '../media/generated/ColumnItemId';
	import type { ColumnItemDropTarget } from '../media/generated/ColumnItemDropTarget';
	import type { MatrixEdit } from '../media/generated/MatrixEdit';
	import type { MatrixFileTarget } from '../media/generated/MatrixFileTarget';
	import type { MatrixState } from './authoring';
	import { columnAtAxis, columnGroupInset, gridSize, projectGrid, rowOffset } from './viewport';
	import GridCreationHeaders from './GridCreationHeaders.svelte';
	import type { MatrixRenderStatus } from '../preview/generated/MatrixRenderStatus';
	import GridLabel from './GridLabel.svelte';
	import GridRowHeader from './GridRowHeader.svelte';
	import GroupRails from './GroupRails.svelte';
	import ColumnGroupHeaders from './ColumnGroupHeaders.svelte';
	import OscQueryStatus from '../applications/OscQueryStatus.svelte';
	import type { ColumnGroupSnapshot } from '../media/generated/ColumnGroupSnapshot';
	import CellPreviews from './CellPreviews.svelte';
	import MatrixTransport from './MatrixTransport.svelte';
	import PlaybackLine from './PlaybackLine.svelte';
	import { playbackLines } from './playback-mix';
	import ParameterTrigger from './ParameterTrigger.svelte';
	import { rowDropTarget, type GridDrag } from './grid-drag';
	import { CELL_DRAG_TYPE, readCellDrag, type CellDrag } from './cell-transfer';
	import { sameSelection } from './selection';
	import { getContainerColorForNode } from 'golden_ui/store/node-types';
	import { canEditParameterValue } from 'golden_ui/store/parameter-value-access';
	import './grid-appearance.css';
	type SelectionInput = PointerEvent | MouseEvent | KeyboardEvent;
	let {
		snapshot,
		selected,
		node,
		observation,
		observationReceivedAt = 0,
		disabled,
		transportDisabled = disabled,
		viewport,
		scroll = { top: 0, left: 0 },
		onscrollposition = () => {},
		select,
		selectRow,
		selectColumn,
		selectGroup,
		clearSelection,
		trigger,
		drop,
		dropAsset,
		cellSource,
		cellDrop,
		cellCopy,
		cellPaste,
		edit,
		menu,
		createMenu
	}: {
		snapshot: MatrixViewportSnapshot;
		selected: MatrixState['selected'];
		node: MatrixState['node'];
		observation: MatrixRenderStatus | null;
		observationReceivedAt?: number;
		disabled: boolean;
		transportDisabled?: boolean;
		viewport(value: MatrixViewport): void;
		scroll?: { top: number; left: number };
		onscrollposition?(value: { top: number; left: number }, media: string): void;
		select(row: MatrixViewRow, column: ColumnSnapshot, event: SelectionInput, uuid?: string): void;
		selectRow(row: MatrixViewRow, event: SelectionInput): void;
		selectColumn(column: ColumnSnapshot, event: SelectionInput): void;
		selectGroup(group: ColumnGroupSnapshot, event: SelectionInput): void;
		clearSelection(): void;
		trigger(row: MatrixViewRow, column: ColumnSnapshot): void;
		drop(row: MatrixViewRow, column: ColumnSnapshot, source: string, copy: boolean): void;
		dropAsset?(target: MatrixFileTarget, input: MediaImport): Promise<void>;
		cellSource(cell: string): CellDrag | null;
		cellDrop(source: CellDrag, layer: string, column: string, event: DragEvent): void;
		cellCopy(cell: string, cut?: boolean): boolean;
		cellPaste(layer: string, column: string, reference?: boolean): Promise<boolean>;
		edit(value: MatrixEdit): Promise<unknown>;
		createMenu(event: MouseEvent, axis: 'Column' | 'Layer'): void;
		menu(
			event: MouseEvent,
			row?: MatrixViewRow,
			column?: ColumnSnapshot,
			creationOnly?: boolean,
			group?: ColumnGroupSnapshot
		): void;
	} = $props();
	const session = $derived(appState.session);
	const selectedNodes = $derived(new Set(session?.selectedNodesIds ?? []));
	const groupDepths = $derived(
		new Map(snapshot.column_groups.map((group) => [group.id, group.depth]))
	);
	// Coordinates retain the sparse edit/clipboard address. Selection still requires a document node.
	function isSelected(uuid: string | undefined) {
		const node = uuid ? session?.graph.state.nodesById.getByUuid(uuid) : null;
		return node != null && selectedNodes.has(node.node_id);
	}
	function itemColor(uuid: string | undefined) {
		const node = uuid ? session?.graph.state.nodesById.getByUuid(uuid) : null;
		return node?.meta.presentation?.color ? getContainerColorForNode(node) : null;
	}
	function isEnabled(uuid: string) {
		const node = session?.graph.state.nodesById.getByUuid(uuid);
		return node != null && session?.isNodeEnabledInHierarchy(node.node_id) === true;
	}
	const layerRequests = $derived(
		new Map(snapshot.playback.layers.map((request) => [request.layer, request] as const))
	);
	const submittedLayers = $derived(
		new Map((observation?.submitted?.layers ?? []).map((entry) => [entry.layer, entry] as const))
	);
	const weights = $derived(playbackLines(observation?.mix));
	let playbackTime = $state(0);
	$effect(() => {
		const origin = observation?.observed_at_ms;
		const received = observationReceivedAt;
		const until = weights.until;
		if (origin == null) return;
		let animation = 0;
		const tick = (now: number) => {
			const time = origin + Math.max(0, now - received);
			playbackTime = time;
			if (time < until) animation = requestAnimationFrame(tick);
		};
		tick(performance.now());
		return () => cancelAnimationFrame(animation);
	});
	const time = () => playbackTime;
	const cells = $derived(
		new Map(
			snapshot.cells.map((value) => [`${value.cell.layer}:${value.cell.definition.column}`, value])
		)
	);
	const extensions = $derived(
		new Map(
			snapshot.cell_extensions.map((extension) => [
				`${extension.layer}:${extension.column}`,
				extension
			])
		)
	);
	const spanEnds = $derived.by(() => {
		const ends = new Map<string, MatrixCellSpanEnd[]>();
		for (const end of snapshot.cell_span_ends) {
			const address = `${end.layer}:${end.column}`;
			const existing = ends.get(address);
			if (existing) existing.push(end);
			else ends.set(address, [end]);
		}
		return ends;
	});
	let element: HTMLDivElement;
	let fileDropArea = $state<HTMLDivElement>();
	function assetDestination(element: Element, event: DragEvent) {
		return disabled || !dropAsset
			? null
			: matrixAssetDrop(
					element,
					event,
					(layer, column) => cells.get(`${layer}:${column}`)?.cell.media != null,
					dropAsset
				);
	}
	let dragging = $state<GridDrag | null>(null);
	let cellDragging = $state(false);
	let highlighted: HTMLElement | null = null;
	type ColumnInsertion = { left: number; top: number };
	type DropHint = {
		edit: MatrixEdit;
		element: HTMLElement;
		position: string;
		insertion?: ColumnInsertion;
	};
	let columnInsertion = $state.raw<ColumnInsertion | null>(null);
	let dragIdentity = '';
	const documentIdentity = $derived(JSON.stringify([snapshot.project, snapshot.media]));
	let dragFromControl = false;
	function clearDropHint() {
		highlighted?.removeAttribute('data-matrix-drop-position');
		highlighted = null;
		columnInsertion = null;
	}
	function endDrag() {
		clearDropHint();
		dragging = null;
		cellDragging = false;
		dragFromControl = false;
	}
	$effect(() => {
		const identity = documentIdentity;
		if (identity !== dragIdentity) {
			dragIdentity = identity;
			endDrag();
		}
	});
	function startDrag(event: DragEvent, value: GridDrag) {
		if (
			disabled ||
			dragFromControl ||
			!event.dataTransfer ||
			(event.target instanceof Element &&
				event.target.closest('input, select, textarea, [data-matrix-row-controls]'))
		) {
			event.preventDefault();
			return;
		}
		event.stopPropagation();
		dragging = value;
		event.dataTransfer.effectAllowed = 'move';
		if (value.kind === 'Column') {
			const column = session?.graph.state.nodesById.getByUuid(value.column);
			if (column) beginNodeDrag(event, column, session);
		}
		event.dataTransfer.setData('application/x-mapgyver-matrix-drag', JSON.stringify(value));
	}
	function columnNodeDrop(event: DragEvent) {
		if (disabled || !(event.target instanceof Element)) return null;
		const header = event.target.closest<HTMLElement>('[data-matrix-drop="Column"]');
		const id = header?.dataset.columnId;
		const column = id ? session?.graph.state.nodesById.getByUuid(id) : null;
		return header && column ? { header, column } : null;
	}
	function startCellDrag(event: DragEvent, cell: string) {
		const source = disabled ? null : cellSource(cell);
		if (!source || !event.dataTransfer) {
			event.preventDefault();
			return;
		}
		event.stopPropagation();
		event.dataTransfer.effectAllowed = 'all';
		event.dataTransfer.setData(CELL_DRAG_TYPE, JSON.stringify(source));
		cellDragging = true;
	}
	function cellTarget(event: DragEvent) {
		if (
			disabled ||
			!event.dataTransfer?.types.includes(CELL_DRAG_TYPE) ||
			!(event.target instanceof Element)
		)
			return null;
		const target = event.target.closest<HTMLElement>('[data-cell-drop]');
		return target && element.contains(target) ? target : null;
	}
	function columnDropAt(header: HTMLElement, item: ColumnItemId, x: number): DropHint | null {
		const rect = header.getBoundingClientRect();
		const viewportRect = element.getBoundingClientRect();
		const right = viewportRect.left + element.clientWidth;
		const left = viewportRect.left + gridSize.label * metrics.rem;
		const groups = snapshot.column_groups;
		const axisEdge = (slot: number) =>
			viewportRect.left +
			(projection.columnOrigin - projection.left + slot * projection.column) * metrics.rem;
		let target: ColumnItemDropTarget;
		let parent: string | null;
		let top = viewportRect.top;

		if (header.dataset.matrixDrop === 'ColumnGroup') {
			const group = groups.find((group) => group.id === header.dataset.columnGroupId);
			if (!group || group.id === item.id) return null;
			const sibling: ColumnItemId = { kind: 'Group', id: group.id };
			// Offer sibling placement only near a real edge, including when the band is clipped.
			const edge = Math.min(metrics.rem, rect.width / 3);
			if (axisEdge(group.axis_start) >= left - 1 && x < rect.left + edge)
				target = { kind: 'Before', item: sibling };
			else if (axisEdge(group.axis_start + group.axis_count) <= right + 1 && x >= rect.right - edge)
				target = { kind: 'After', item: sibling };
			else target = { kind: 'Inside', group: group.id };
			parent = target.kind === 'Inside' ? group.id : group.parent;
			top = Math.max(top, rect.top);
		} else {
			const column = snapshot.columns.find((column) => column.id === header.dataset.columnId);
			if (!column || column.id === item.id) return null;
			const start = axisEdge(column.axis_index);
			const end = axisEdge(column.axis_index + 1);
			const before = start >= left - 1 && (end > right || x < (start + end) / 2);
			if (!before && end > right + 1) return null;
			target = {
				kind: before ? 'Before' : 'After',
				item: { kind: 'Column', id: column.id }
			};
			parent = column.parent;
			if (parent) top = rect.top;
		}
		for (let ancestor = parent; item.kind === 'Group' && ancestor;) {
			if (ancestor === item.id) return null;
			ancestor = groups.find((group) => group.id === ancestor)?.parent ?? null;
		}
		const edit: MatrixEdit = { kind: 'DropColumnItem', item, target };
		if (target.kind === 'Inside') return { edit, element: header, position: 'inside' };
		const before = target.kind === 'Before';
		return {
			edit,
			element: header,
			position: before ? 'left' : 'right',
			insertion: {
				left: Math.min(right, Math.max(left, before ? rect.left : rect.right)) - viewportRect.left,
				top: top - viewportRect.top
			}
		};
	}
	function dropAt(event: DragEvent): DropHint | null {
		if (!element || !dragging || disabled || !(event.target instanceof Element)) return null;
		const header = event.target.closest<HTMLElement>('[data-matrix-drop]');
		if (dragging.kind !== 'Item') {
			const item =
				dragging.kind === 'Column'
					? { kind: 'Column' as const, id: dragging.column }
					: { kind: 'Group' as const, id: dragging.group };
			if (header?.dataset.matrixDrop === 'ColumnGroup' || header?.dataset.matrixDrop === 'Column')
				return columnDropAt(header, item, event.clientX);
			if (
				header?.dataset.matrixDrop === 'Root' ||
				event.target === element ||
				event.target.classList.contains('canvas')
			)
				return {
					edit: { kind: 'DropColumnItem', item, target: { kind: 'Root' } },
					element: header ?? element,
					position: 'inside'
				};
			return null;
		}
		if (header?.dataset.matrixDrop === 'Item') {
			const row = snapshot.rows.find((row) => row.item.id.id === header.dataset.rowId);
			if (!row || row.item.id.id === dragging.item.id) return null;
			const rect = header.getBoundingClientRect();
			const target = rowDropTarget(row, (event.clientY - rect.top) / rect.height);
			return {
				edit: { kind: 'DropItem', item: dragging.item, target },
				element: header,
				position: target.kind.toLowerCase()
			};
		}
		if (
			header?.dataset.matrixDrop === 'Root' ||
			event.target === element ||
			event.target.classList.contains('canvas')
		)
			return {
				edit: { kind: 'DropItem', item: dragging.item, target: { kind: 'Root' } },
				element: header ?? element,
				position: 'inside'
			};
		return null;
	}
	let metrics = $state({ top: 0, left: 0, width: 0, height: 0, rem: 1 });
	const projection = $derived(
		projectGrid(
			metrics,
			snapshot.row_total,
			snapshot.axis_total,
			snapshot.axis_depth,
			snapshot.group_total
		)
	);
	function measure() {
		if (!element) return;
		clearDropHint();
		metrics = {
			top: element.scrollTop,
			left: element.scrollLeft,
			width: element.clientWidth,
			height: element.clientHeight,
			rem: Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 1
		};
		onscrollposition(
			{ top: metrics.top / metrics.rem, left: metrics.left / metrics.rem },
			snapshot.media
		);
	}
	function extendParameter(cell: string) {
		if (
			disabled ||
			session?.status !== 'connected' ||
			session.loading.visible ||
			session.historyBusy ||
			session.hasActiveEditSession ||
			session.projectGeneration === null
		)
			return null;
		const graph = session.graph.state;
		const owner = graph.nodesById.getByUuid(cell);
		if (!owner) return null;
		const declared = (parent: number, declaration: string) =>
			(graph.structuralChildrenById.get(parent) ?? [])
				.map((id) => graph.nodesById.get(id))
				.find((node) => node?.decl_id === declaration);
		const folder = declared(owner.node_id, 'parameters');
		const node = folder && declared(folder.node_id, 'parameters/extend');
		if (!canEditParameterValue(node) || node?.data.kind !== 'parameter') return null;
		const { value, event_behaviour } = node.data.param;
		return value.kind === 'int' ? { session, node, value: value.value, event_behaviour } : null;
	}
	async function extendCell(
		target: NonNullable<ReturnType<typeof extendParameter>>,
		count: number
	) {
		if (target.value === count) return true;
		try {
			await target.session.sendIntent({
				kind: 'setParam',
				node: target.node.node_id,
				value: { kind: 'int', value: count },
				behaviour: target.event_behaviour
			});
			return true;
		} catch (error) {
			console.error('Matrix Cell Extend failed', error);
			return false;
		}
	}
	type ExtendDrag = {
		pointer: number;
		cell: string;
		label: string;
		layer: string;
		column: number;
		axis: number;
		start: number;
		session: WorkbenchSession;
		generation: number;
		revision: number;
		document: string;
	};
	let extendingCell = $state.raw<ExtendDrag | null>(null);
	let extendDraft = $state<number | null>(null);
	let extendX = 0;
	let extendFrame = 0;
	function extendHandles(
		layer: string,
		column: ColumnSnapshot,
		ordinal: number,
		cell?: MatrixViewCell
	) {
		const drag = extendingCell;
		const handles = (spanEnds.get(`${layer}:${column.id}`) ?? []).filter(
			(end) => end.origin !== drag?.cell || extendDraft === null
		);
		if (
			drag &&
			extendDraft !== null &&
			drag.layer === layer &&
			drag.column + extendDraft === ordinal
		) {
			handles.push({
				layer,
				column: column.id,
				origin: drag.cell,
				origin_label: drag.label,
				origin_axis: drag.axis,
				origin_index: drag.column
			});
		}
		const remaining = snapshot.column_total - ordinal - 1;
		if (cell?.cell.media && (cell.cell.id !== drag?.cell || extendDraft === null)) {
			const count = cell.cell.definition.settings.extend;
			if ((remaining > 0 && count === 0) || (remaining === 0 && count > 0))
				handles.push({
					layer,
					column: column.id,
					origin: cell.cell.id,
					origin_label: column.label,
					origin_axis: column.axis_index,
					origin_index: ordinal
				});
		}
		return handles;
	}
	function stopExtending() {
		const drag = extendingCell;
		extendingCell = null;
		extendDraft = null;
		cancelAnimationFrame(extendFrame);
		extendFrame = 0;
		if (drag && element.hasPointerCapture(drag.pointer))
			element.releasePointerCapture(drag.pointer);
	}
	function updateExtend(drag: ExtendDrag, x: number) {
		if (extendDraft === null && Math.abs(x - drag.start) < 3) return null;
		const left = element.getBoundingClientRect().left + element.clientLeft;
		const axis = Math.min(
			snapshot.axis_total - 1,
			Math.floor(
				(x - left + metrics.left - projection.columnOrigin * metrics.rem) /
					(projection.column * metrics.rem)
			)
		);
		const column = axis <= drag.axis ? drag.column : columnAtAxis(snapshot, axis);
		if (column === null) return null;
		const count = Math.max(0, column - drag.column);
		extendDraft = count;
		return count;
	}
	function trackExtend() {
		const drag = extendingCell;
		if (!drag) return;
		const left = element.getBoundingClientRect().left + element.clientLeft;
		const right = left + element.clientWidth;
		const labelEdge = left + Math.min(gridSize.label * metrics.rem, element.clientWidth / 2);
		if (Math.abs(extendX - drag.start) >= 3 || extendDraft !== null) {
			const speed = Math.max(0, extendX - right + 28) - Math.max(0, labelEdge + 28 - extendX);
			if (speed) element.scrollLeft += Math.max(-24, Math.min(24, speed / 2));
			updateExtend(drag, extendX);
		}
		extendFrame = requestAnimationFrame(trackExtend);
	}
	function startExtending(event: PointerEvent, end: MatrixCellSpanEnd) {
		const target = extendParameter(end.origin);
		if (!target || event.button !== 0 || !event.isPrimary || extendingCell) return;
		extendFocus = null;
		event.preventDefault();
		event.stopPropagation();
		(event.currentTarget as HTMLElement).focus({ preventScroll: true });
		element.setPointerCapture(event.pointerId);
		extendingCell = {
			pointer: event.pointerId,
			cell: end.origin,
			label: end.origin_label,
			layer: end.layer,
			axis: end.origin_axis,
			column: end.origin_index,
			start: event.clientX,
			session: target.session,
			generation: target.session.snapshotGeneration,
			revision: snapshot.revision,
			document: documentIdentity
		};
		extendX = event.clientX;
		extendFrame = requestAnimationFrame(trackExtend);
	}
	function currentExtend(drag: ExtendDrag) {
		return (
			session === drag.session &&
			session.snapshotGeneration === drag.generation &&
			snapshot.revision === drag.revision &&
			documentIdentity === drag.document &&
			extendParameter(drag.cell)
		);
	}
	function finishExtending(event: PointerEvent, commit: boolean) {
		const drag = extendingCell;
		if (!drag || event.pointerId !== drag.pointer) return;
		const target = commit && currentExtend(drag);
		const count = target ? updateExtend(drag, event.clientX) : null;
		stopExtending();
		if (target && count !== null) void extendCell(target, count);
	}
	$effect(() => {
		const drag = extendingCell;
		if (drag && !currentExtend(drag)) stopExtending();
	});
	let extendFocus = $state.raw<{
		cell: string;
		end: number;
		from: HTMLElement;
		document: string;
	} | null>(null);
	$effect(() => {
		const focus = extendFocus;
		void snapshot;
		void disabled;
		if (!focus) return;
		if (focus.document !== documentIdentity) {
			extendFocus = null;
			return;
		}
		const handle = element.querySelector<HTMLElement>(
			`[data-extend-owner="${CSS.escape(focus.cell)}"][data-extend-end="${focus.end}"]`
		);
		if (!handle) return;
		if (document.activeElement === focus.from || document.activeElement === document.body)
			handle.focus();
		extendFocus = null;
	});
	async function extendKey(event: KeyboardEvent, end: MatrixCellSpanEnd, maximum: number) {
		const target = extendParameter(end.origin);
		if (!target || extendingCell) return;
		const values: Record<string, number> = {
			ArrowLeft: target.value - 1,
			ArrowDown: target.value - 1,
			ArrowRight: target.value + 1,
			ArrowUp: target.value + 1,
			Home: 0,
			End: maximum
		};
		const count = values[event.key];
		if (count === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
		event.preventDefault();
		event.stopPropagation();
		const next = Math.max(0, Math.min(maximum, count));
		if (next === target.value) return;
		const focus = {
			cell: end.origin,
			end: end.origin_index + next,
			from: event.currentTarget as HTMLElement,
			document: documentIdentity
		};
		extendFocus = focus;
		if (!(await extendCell(target, next)) && extendFocus === focus) extendFocus = null;
	}
	function transferKey(event: KeyboardEvent) {
		if (
			!disabled &&
			(event.ctrlKey || event.metaKey) &&
			event.target instanceof Element &&
			!event.target.closest('input,textarea,select,[contenteditable=true],[role=slider]')
		) {
			const selectedCell =
				snapshot.selected && sameSelection(snapshot.selected.selection, selected)
					? snapshot.selected.cell?.cell
					: selected?.item
						? cells.get(`${selected.item.id}:${selected.column}`)?.cell
						: null;
			const key = event.key.toLowerCase();
			if (
				(key === 'c' || key === 'x') &&
				!event.altKey &&
				selectedCell &&
				cellCopy(selectedCell.id, key === 'x')
			) {
				event.preventDefault();
				event.stopPropagation();
				return;
			}
			if (key === 'v' && selected?.item?.kind === 'Layer' && selected.column) {
				event.preventDefault();
				event.stopPropagation();
				void cellPaste(selected.item.id, selected.column, event.altKey);
				return;
			}
		}
	}
	function navigate(event: KeyboardEvent) {
		if (
			clearViewportSelection(event, {
				disabled,
				clear: clearSelection,
				cancel: () => {
					if (extendingCell) {
						stopExtending();
						return true;
					}
					if (!dragging && !cellDragging) return false;
					endDrag();
					return true;
				}
			})
		)
			return;
		// Alt+Paste is a specialized Reference action; ordinary clipboard keys use Golden commands.
		if (event.altKey) transferKey(event);
		if (event.target !== element) return;
		const delta: Record<string, ScrollToOptions> = {
			ArrowDown: { top: projection.row * metrics.rem },
			ArrowUp: { top: -projection.row * metrics.rem },
			ArrowRight: { left: projection.column * metrics.rem },
			ArrowLeft: { left: -projection.column * metrics.rem },
			PageDown: { top: element.clientHeight },
			PageUp: { top: -element.clientHeight }
		};
		if (delta[event.key]) {
			event.preventDefault();
			element.scrollBy(delta[event.key]);
		}
	}
	function context(event: MouseEvent) {
		event.preventDefault();
		event.stopPropagation();
		if (disabled) return;
		const target = event.target instanceof Element ? event.target : null;
		const row = snapshot.rows.find(
			(row) => row.item.id.id === target?.closest('[data-row-id]')?.getAttribute('data-row-id')
		);
		const column = snapshot.columns.find(
			(column) => column.id === target?.closest('[data-column-id]')?.getAttribute('data-column-id')
		);
		const group = snapshot.column_groups.find(
			(group) =>
				group.id === target?.closest('[data-column-group-id]')?.getAttribute('data-column-group-id')
		);
		menu(event, row, column, false, group);
	}
	$effect(() => {
		const wanted = projection.viewport;
		untrack(() => viewport(wanted));
	});
	onMount(() => {
		const deleteCell = registerCommandHandler(
			'edit.deleteSelection',
			({ event }) => {
				if (!event || !(event.target instanceof Element) || !element.contains(event.target))
					return false;
				const target = event.target;
				const slot = target.closest<HTMLElement>('[data-cell-drop]');
				if (!slot) return false;
				if (target.closest('input,textarea,select,[contenteditable=true],[role=slider]'))
					return true;
				const { cellLayer: layer, cellColumn: column } = slot.dataset;
				const cell = cells.get(`${layer}:${column}`);
				// Empty and inherited slots can still have another document node selected.
				event.stopPropagation();
				if (!disabled && !event.repeat && layer && column && (cell?.cell.media || cell?.audio_only))
					void edit({ kind: 'RemoveCell', layer, column });
				return true;
			},
			{ priority: 200 }
		);
		const commands = (['edit.copy', 'edit.cut', 'edit.paste'] as const).map((command) =>
			registerCommandHandler(
				command,
				({ event }) => {
					if (
						!event ||
						!(event.target instanceof Element) ||
						!element.contains(event.target) ||
						event.target.closest('input,textarea,select,[contenteditable=true],[role=slider]')
					)
						return false;
					// Claim this panel's clipboard command before generic subtree editing can run.
					event.stopPropagation();
					transferKey(event);
					return true;
				},
				{ priority: 200 }
			)
		);
		const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 1;
		element.scrollTop = scroll.top * rem;
		element.scrollLeft = scroll.left * rem;
		const resize = new ResizeObserver(measure);
		resize.observe(element);
		measure();
		return () => {
			stopExtending();
			resize.disconnect();
			deleteCell();
			for (const dispose of commands) dispose();
		};
	});
</script>

<svelte:window
	ondragend={endDrag}
	onblur={stopExtending}
	onkeydown={(event) => {
		if (event.key !== 'Escape' || !extendingCell) return;
		event.preventDefault();
		stopExtending();
	}} />

<div class="matrix-viewport-shell">
	<div class="viewport-container" bind:this={fileDropArea}>
		<div
			class="viewport"
			class:resizing-extend={extendingCell !== null}
			data-local-context-menu
			bind:this={element}
			onscroll={measure}
			onscrollcapture={clearDropHint}
			onkeydown={navigate}
			onpointermove={(event) => {
				if (extendingCell?.pointer !== event.pointerId) return;
				extendX = event.clientX;
				updateExtend(extendingCell, extendX);
			}}
			onpointerup={(event) => finishExtending(event, true)}
			onpointercancel={(event) => finishExtending(event, false)}
			onlostpointercapture={(event) => finishExtending(event, false)}
			onpointerdown={(event) => {
				dragFromControl =
					event.target instanceof Element && !!event.target.closest('[data-matrix-row-controls]');
				if (!dragFromControl && clearViewportSelection(event, { disabled, clear: clearSelection }))
					element.focus({ preventScroll: true });
			}}
			oncontextmenu={context}
			ondragover={(event) => {
				const nodeDrop = columnNodeDrop(event);
				if (nodeDrop && previewNodeDrop(event, nodeDrop.column, session)) {
					clearDropHint();
					highlighted = nodeDrop.header;
					highlighted.setAttribute('data-matrix-drop-position', 'inside');
					return;
				}
				const cell = cellTarget(event);
				if (cell) {
					clearDropHint();
					event.preventDefault();
					event.stopPropagation();
					if (event.dataTransfer) event.dataTransfer.dropEffect = event.altKey ? 'copy' : 'move';
					highlighted = cell;
					cell.setAttribute('data-matrix-drop-position', 'inside');
					return;
				}
				const target = dropAt(event);
				if (!target) {
					clearDropHint();
					return;
				}
				event.preventDefault();
				event.stopPropagation();
				if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
				if (highlighted !== target.element) clearDropHint();
				highlighted = target.element;
				highlighted.setAttribute('data-matrix-drop-position', target.position);
				columnInsertion = target.insertion ?? null;
			}}
			ondragleave={(event) => {
				if (!(event.relatedTarget instanceof Node) || !element?.contains(event.relatedTarget))
					clearDropHint();
			}}
			ondrop={(event) => {
				const nodeDrop = columnNodeDrop(event);
				if (nodeDrop && completeNodeDrop(event, nodeDrop.column, session)) {
					endDrag();
					return;
				}
				const cell = cellTarget(event);
				if (event.dataTransfer?.types.includes(CELL_DRAG_TYPE)) {
					const source = readCellDrag(event.dataTransfer.getData(CELL_DRAG_TYPE));
					endDrag();
					event.preventDefault();
					event.stopPropagation();
					if (source && cell?.dataset.cellLayer && cell.dataset.cellColumn)
						cellDrop(source, cell.dataset.cellLayer, cell.dataset.cellColumn, event);
					return;
				}
				const target = dropAt(event);
				endDrag();
				if (!target) return;
				event.preventDefault();
				event.stopPropagation();
				void edit(target.edit);
			}}
			role="grid"
			aria-label="Scrollable Matrix grid"
			aria-rowcount={snapshot.row_total + 2}
			aria-colcount={snapshot.axis_total + 2}
			tabindex="0"
			style:--row={`${projection.row}rem`}
			style:--column={`${projection.column}rem`}
			style:--header={`${gridSize.header}rem`}
			style:--preview-label-height={`${gridSize.previewLabel}rem`}
			style:--label={`${gridSize.label}rem`}>
			<div
				class="canvas"
				style:--minimum-width={`${projection.minimumWidth}rem`}
				style:--minimum-height={`${projection.minimumHeight}rem`}
				style:--group-height-limit={`${projection.groupHeightLimit}rem`}
				style:--maximum-extent={`${gridSize.maximum}rem`}>
				<div
					class="header-bed"
					aria-hidden="true"
					style:top={`${projection.top}rem`}
					style:left={`${projection.left}rem`}
					style:width={`${metrics.width}px`}
					style:height={`${projection.header}rem`}>
				</div>
				<div
					class="corner"
					data-matrix-drop="Root"
					title="Drop a row here to move it to Matrix root"
					role="toolbar"
					aria-label="Matrix actions"
					style:top={`${projection.top + projection.groupHeight}rem`}
					style:left={`${projection.left}rem`}>
					<ParameterTrigger
						owner={snapshot.media}
						field="stop_all"
						label="Trigger Stop All"
						title="Stop All"
						disabled={transportDisabled}
						tinted />
					<OscQueryStatus owner={snapshot.media} hideOffline />
					<MatrixTransport media={snapshot.media} disabled={transportDisabled} row="columns" />
				</div>
				<GridCreationHeaders
					{projection}
					rows={snapshot.row_total}
					columns={snapshot.axis_total}
					{disabled}
					menu={createMenu} />
				<ColumnGroupHeaders
					identity={documentIdentity}
					media={snapshot.media}
					groups={snapshot.column_groups}
					requested={snapshot.requested_column_groups}
					{observation}
					{transportDisabled}
					start={snapshot.axis_start}
					end={snapshot.axis_start + projection.viewport.axis_count}
					depth={snapshot.axis_depth}
					height={projection.groupHeight}
					width={metrics.width / Math.max(metrics.rem, 1)}
					top={projection.top}
					left={projection.left}
					origin={projection.columnOrigin}
					columnSize={projection.column}
					{isSelected}
					{itemColor}
					{isEnabled}
					{disabled}
					select={selectGroup}
					{edit}
					drag={(event, group) => startDrag(event, { kind: 'ColumnGroup', group })} />
				<div role="row" aria-rowindex="1">
					{#each snapshot.columns as column (column.id)}
						{@const lines = weights.columns.get(column.id)}
						{@const depth = groupDepths.get(column.parent ?? '')}
						<div
							class="heading"
							data-matrix-drop="Column"
							draggable={!disabled}
							ondragstart={(event) => startDrag(event, { kind: 'Column', column: column.id })}
							role="columnheader"
							tabindex="0"
							data-column-id={column.id}
							aria-selected={isSelected(column.id)}
							style:--matrix-item-color={itemColor(column.id)}
							style:--heading-inset={depth === undefined
								? undefined
								: `${columnGroupInset(depth) + 0.1}rem`}
							class:custom-color={itemColor(column.id) != null}
							class:disabled-item={!isEnabled(column.id)}
							use:selectOnPress={{ disabled, select: (event) => selectColumn(column, event) }}
							use:viewportContour={{
								selected: isSelected(column.id),
								enabled: isEnabled(column.id),
								identity: documentIdentity
							}}
							aria-colindex={column.axis_index + 2}
							class:requested={snapshot.playback.desired_column === column.id}
							class:submitted={observation?.submitted?.columns.includes(column.id) === true}
							style:top={`${projection.top + projection.groupHeight}rem`}
							style:left={`${projection.columnOrigin + column.axis_index * projection.column}rem`}>
							<div class="column-label">
								<GridLabel
									label={column.label}
									{disabled}
									select={(event) => selectColumn(column, event)}
									rename={async (label) =>
										Boolean(await edit({ kind: 'RenameColumn', column: column.id, label }))} />
							</div>
							<div class="column-state">
								<OscQueryStatus owner={column.application} />
								<ParameterTrigger
									disabled={transportDisabled}
									owner={column.id}
									field="play"
									icon={playIcon}
									label={`Launch ${column.label}`}
									tinted />
								<ParameterTrigger
									owner={column.id}
									field="stop"
									label={`Stop ${column.label}`}
									disabled={transportDisabled}
									tinted />
							</div>
							<PlaybackLine {lines} {time} column />
						</div>
					{/each}
				</div>
				{#each snapshot.rows as row, index (row.item.id.id)}
					{@const columnEnd = projection.columnOrigin + snapshot.axis_total * projection.column}
					<div
						class="row"
						class:group={row.item.id.kind === 'Group'}
						role="row"
						data-row-id={row.item.id.id}
						aria-rowindex={snapshot.row_start + index + 2}
						style:--row={`${row.item.id.kind === 'Group' ? projection.groupRow : projection.row}rem`}
						style:top={`${projection.rowOrigin + rowOffset(row, projection)}rem`}>
						<GridRowHeader
							{row}
							left={projection.left}
							{disabled}
							{transportDisabled}
							selected={isSelected(row.item.id.id)}
							color={itemColor(row.item.id.id)}
							identity={documentIdentity}
							select={(event) => selectRow(row, event)}
							rename={async (label) =>
								Boolean(await edit({ kind: 'RenameItem', item: row.item.id, label }))}
							startDrag={(event) => startDrag(event, { kind: 'Item', item: row.item.id })} />
						{#each snapshot.columns as column, columnIndex (column.id)}
							{@const cell = cells.get(`${row.item.id.id}:${column.id}`)}
							{@const ordinal = snapshot.column_start + columnIndex}
							{@const resizingOrigin = extendingCell && extendingCell.cell === cell?.cell.id}
							{@const extendPreview =
								extendDraft !== null &&
								extendingCell &&
								row.item.id.id === extendingCell.layer &&
								ordinal >= extendingCell.column &&
								ordinal <= extendingCell.column + extendDraft}
							{@const authoredExtension = extensions.get(`${row.item.id.id}:${column.id}`)}
							{@const removingExtension =
								extendDraft !== null &&
								!extendPreview &&
								authoredExtension?.origin === extendingCell?.cell}
							{@const extension = removingExtension
								? undefined
								: (authoredExtension ??
									(extendPreview && extendingCell && !resizingOrigin
										? { origin: extendingCell.cell, origin_label: extendingCell.label }
										: undefined))}
							{@const original =
								(resizingOrigin ? extendDraft : null) ?? cell?.cell.definition.settings.extend ?? 0}
							{@const handles = extendHandles(row.item.id.id, column, ordinal, cell)}
							{@const conflict = extension && cell?.cell.media}
							{@const extending = extension && !conflict}
							{@const selectionId = cell?.cell.id ?? extension?.origin}
							{@const atFocusedAddress =
								selected?.item?.id === row.item.id.id && selected.column === column.id}
							{@const cellSelected =
								isSelected(selectionId) &&
								(cell
									? selectionId !== node || atFocusedAddress
									: selectionId === node && atFocusedAddress)}
							{@const emptyCell =
								row.item.id.kind === 'Layer' &&
								!cell?.cell.media &&
								!cell?.audio_only &&
								!extending}
							{@const lines =
								(cell || authoredExtension) &&
								isEnabled(row.item.id.id) &&
								(!cell || isEnabled(cell.cell.id)) &&
								(!authoredExtension || cell?.cell.media || isEnabled(authoredExtension.origin))
									? weights.cell(row.item.id.id, column.id)
									: undefined}
							{@const active = lines !== undefined}
							{@const requested =
								(layerRequests.has(row.item.id.id)
									? layerRequests.get(row.item.id.id)?.column
									: snapshot.playback.desired_column) === column.id}
							{@const submitted = (submittedLayers.get(row.item.id.id)?.columns ?? []).includes(
								column.id
							)}
							<SourceDropZone
								disabled={disabled || row.item.id.kind !== 'Layer'}
								addLabel="Set media"
								replaceOnly={cell?.cell.media ? column.id : null}
								data-column-id={column.id}
								data-cell-drop={row.item.id.kind === 'Layer' ? '' : undefined}
								data-cell-layer={row.item.id.id}
								data-cell-column={column.id}
								style={`position:absolute;top:0;left:${projection.columnOrigin + column.axis_index * projection.column}rem;width:var(--column);height:var(--row)`}
								onsource={(source, _target, event) => drop(row, column, source, event.altKey)}>
								<button
									class="cell"
									draggable={cell != null && row.item.id.kind === 'Layer' && !disabled}
									data-cell-id={cell?.cell.id}
									data-extend-preview={extendPreview
										? !resizingOrigin && cell?.cell.media
											? 'override'
											: 'span'
										: removingExtension
											? 'removed'
											: undefined}
									ondragstart={(event) => {
										if (cell) startCellDrag(event, cell.cell.id);
									}}
									class:has-preview={cell?.source_preview != null && !cell?.source_missing}
									class:video-cell={cell?.source_video != null}
									class:empty-cell={emptyCell}
									class:extending={Boolean(extending)}
									class:group-cell={row.item.id.kind === 'Group'}
									role="gridcell"
									{disabled}
									aria-selected={cellSelected}
									style:--matrix-item-color={itemColor(cell?.cell.id)}
									class:custom-color={itemColor(cell?.cell.id) != null}
									aria-colindex={column.axis_index + 2}
									use:selectOnPress={{
										disabled: disabled || (!cell && !extending && row.item.id.kind === 'Layer'),
										select: (event) => select(row, column, event, selectionId)
									}}
									use:viewportContour={{
										selected: cellSelected,
										hoverWithin: '[data-cell-drop]',
										identity: documentIdentity
									}}
									ondblclick={() => {
										if (row.item.id.kind === 'Layer') trigger(row, column);
									}}
									data-requested={requested}
									data-submitted={submitted}
									data-active={active}
									title={`${row.item.label} / ${column.label}`}>
									{#if cell}<span class="cell-lifecycle"
											><OscQueryStatus owner={cell.cell.definition.application} hideOffline /></span
										>{/if}
									{#if cell?.source_video}
										<CellMediaProgress media={cell.source_video} {active} />
									{/if}
									{#if row.item.id.kind === 'Layer'}<span
											class="extend-preview-fill"
											aria-hidden="true"></span
										>{/if}
									{#if emptyCell}<span
											class="empty-icon"
											aria-hidden="true"
											style:mask-image={`url("${emptyIcon}")`}></span
										>{/if}
									{#if conflict}
										<span
											class="extension-tag extension-warning"
											title={`Media set here overrides the extension from ${extension.origin_label}.`}>
											<span
												class="warning-icon"
												aria-hidden="true"
												style:mask-image={`url("${warningIcon}")`}></span>
											Media override
										</span>
									{/if}
									<span class="source-label" title={cell?.source_label ?? undefined}
										>{row.item.id.kind === 'Group'
											? ''
											: cell?.source_missing
												? 'Missing source'
												: (cell?.source_label ?? '')}</span>
									{#if extending}
										<span
											class="extension-tag"
											title={`Extends the Cell in ${extension.origin_label}`}>
											From {extension.origin_label}
										</span>
									{:else if cell?.cell.media && (original > 0 || (resizingOrigin && extendDraft !== null))}
										<span
											class="extension-tag extension-origin"
											class:with-warning={Boolean(conflict)}
											title={`Original Cell, extends by ${original}`}>
											Extend +{original}
										</span>
									{/if}
									{#if lines}<PlaybackLine {lines} {time} />{/if}
								</button>
								{#if handles.length}
									<div class="extend-handles">
										{#each handles as end (end.origin)}
											{@const target = extendParameter(end.origin)}
											{@const active = extendingCell?.cell === end.origin}
											{@const count = (active ? extendDraft : null) ?? target?.value ?? 0}
											{@const maximum = snapshot.column_total - end.origin_index - 1}
											{#if target}
												<div
													class="extend-handle"
													class:active
													data-extend-owner={end.origin}
													data-extend-end={ordinal}
													role="slider"
													tabindex="0"
													aria-label={`Extend ${row.item.label} / ${end.origin_label}`}
													aria-valuemin={0}
													aria-valuemax={Math.max(maximum, count)}
													aria-valuenow={count}
													title={`Drag to resize the span from ${end.origin_label}`}
													onpointerdown={(event) => startExtending(event, end)}
													onkeydown={(event) => extendKey(event, end, maximum)}>
													<span
														class="extend-arrow"
														style:mask-image={`url("${arrowIcon}")`}
														aria-hidden="true"></span>
													{#if active && extendDraft !== null}<span
															class="extend-count"
															aria-hidden="true">+{count}</span
														>{/if}
												</div>
											{/if}
										{/each}
									</div>
								{/if}
								{#if cell}
									<span class="cell-controls">
										<ParameterTrigger
											owner={cell.cell.id}
											field="play"
											icon={playIcon}
											label={`Play ${row.item.label} / ${column.label}`}
											disabled={transportDisabled}
											tinted />
										<ParameterTrigger
											owner={cell.cell.id}
											field="stop"
											label={`Stop ${row.item.label} / ${column.label}`}
											disabled={transportDisabled}
											tinted />
									</span>
								{:else if extending}
									<span class="cell-controls">
										<IconButton
											icon={playIcon}
											label={`Play ${row.item.label} / ${column.label}`}
											{disabled}
											onclick={() => trigger(row, column)} />
									</span>
								{/if}
								{#if row.item.id.kind === 'Layer'}
									{#if cell?.cell.media || cell?.audio_only}
										<span class="remove"
											><IconButton
												icon={deleteIcon}
												label={`Remove ${cell.audio_only ? 'audio' : 'media'} from ${row.item.label} / ${column.label}`}
												{disabled}
												onclick={() =>
													edit({
														kind: 'RemoveCell',
														layer: row.item.id.id,
														column: column.id
													})} /></span>
									{:else if !extending}
										<span class="add"
											><IconButton
												icon={addIcon}
												label={`Add Media to ${row.item.label} / ${column.label}`}
												{disabled}
												onclick={(event) => {
													select(row, column, event, selectionId);
													menu(event, row, column, true);
												}} /></span>
									{/if}
								{/if}
							</SourceDropZone>
						{/each}
						{#if dropAsset && row.item.id.kind === 'Layer' && columnEnd < projection.left + metrics.width / metrics.rem}
							<div
								class="new-column-file-drop"
								data-matrix-file-new-column={row.item.id.id}
								style:left={`${columnEnd}rem`}>
							</div>
						{/if}
					</div>
				{/each}
			</div>
		</div>
		<CellPreviews {snapshot} {metrics} />
		<div
			class="label-bed"
			aria-hidden="true"
			style:width={`min(100%, ${gridSize.label}rem)`}
			style:height={`${metrics.height}px`}>
		</div>
		{#if columnInsertion}
			<div
				class="column-drop-guide"
				data-matrix-column-insertion
				aria-hidden="true"
				style:left={`${columnInsertion.left}px`}
				style:top={`${columnInsertion.top}px`}
				style:height={`${projection.header * metrics.rem - columnInsertion.top}px`}>
			</div>
		{/if}
		<GroupRails spans={snapshot.row_groups} {projection} {metrics} />
		{#if dropAsset}
			<FileDropFeedback
				area={fileDropArea}
				resolve={(element, event) => assetDestination(element, event)?.file ?? null}
				custom={{
					matches: matchesShaderDrag,
					resolve: (element, event) => assetDestination(element, event)?.shader ?? null
				}} />
		{/if}
	</div>
</div>

<style>
	.matrix-viewport-shell {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.viewport-container {
		flex: 1;
		min-height: 0;
		min-width: 0;
		position: relative;
		overflow: hidden;
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
	}
	.viewport {
		height: 100%;
		overflow: auto;
		scrollbar-gutter: stable;
		position: relative;
		background: var(--matrix-bed);
		color: var(--gc-color-text);
	}
	.canvas {
		position: relative;
		/* Let layout resolve fit before ResizeObserver updates the projected rows and columns. */
		width: min(var(--maximum-extent), var(--minimum-width));
		height: min(
			var(--maximum-extent),
			calc(var(--minimum-height) + min(var(--group-height-limit), 30%))
		);
		min-width: 100%;
		min-height: 100%;
		/* A stale virtual window or a Cell's UI must not enlarge the scroll range. */
		overflow: clip;
	}
	.header-bed,
	.label-bed {
		position: absolute;
		background: var(--matrix-bed);
		pointer-events: none;
	}
	.header-bed {
		/* Keep scrolling rows out of the gaps between sticky Column cards. */
		z-index: 3;
		pointer-events: auto;
	}
	.label-bed {
		/* The Group wraps and sticky row cards paint above this backing. */
		z-index: 1;
		inset: 0 auto auto 0;
	}
	.corner,
	.heading {
		position: absolute;
		height: calc(var(--header) - 2 * var(--matrix-gap));
		margin: var(--matrix-gap);
		box-sizing: border-box;
		--heading-fill: var(--matrix-card);
		background: var(--heading-fill);
		z-index: 4;
		padding: 0.2rem 0.4rem;
		border: 0.05rem solid var(--matrix-edge);
	}
	.corner {
		width: calc(var(--label) - 2 * var(--matrix-gap));
		z-index: 6;
		display: flex;
		align-items: center;
		gap: 0.25rem;
	}
	.corner > :global([data-matrix-navigation-row]) {
		margin-inline-start: auto;
		flex: none;
		padding-inline-end: 0;
	}
	.heading {
		margin-inline: var(--heading-inset, var(--matrix-gap));
		width: calc(var(--column) - 2 * var(--heading-inset, var(--matrix-gap)));
		padding-inline: 0.3rem;
		display: flex;
		align-items: center;
		gap: 0.2rem;
	}
	.column-state {
		display: flex;
		flex: none;
		align-items: center;
		gap: 0.08rem;
	}
	.column-state > :global(.gc-icon-button) {
		inline-size: 1.35rem;
		padding-inline: 0.07rem;
	}
	.column-label {
		display: flex;
		flex: 1 1 0;
		align-items: center;
		min-width: 0;
	}
	.cell-lifecycle {
		position: absolute;
		inset-block-end: calc(var(--preview-label-height) + 0.55rem);
		inset-inline-end: 0.2rem;
	}
	.heading :global(button) {
		max-width: 100%;
	}
	.requested {
		background: color-mix(in srgb, var(--gc-color-selection) 14%, var(--heading-fill));
	}
	.row {
		position: absolute;
		height: var(--row);
		width: 100%;
	}
	.new-column-file-drop {
		position: absolute;
		inset-block: 0;
		right: 0;
	}
	.heading.custom-color {
		--heading-fill: color-mix(in srgb, var(--matrix-item-color) 17%, var(--matrix-card));
	}
	.group .cell {
		padding-block: 0;
	}
	.cell {
		/* Leave the playback rail inside the inset face even when the face lifts. */
		--matrix-playback-bottom: 0.4rem;
		position: absolute;
		inset: 0;
		box-sizing: border-box;
		height: var(--row);
		width: var(--column);
		overflow-wrap: anywhere;
		white-space: normal;
		background: transparent;
		color: inherit;
		border: 0.05rem solid var(--matrix-edge);
		/* Keep Golden's live contour on the button, but only paint it on the inset face. */
		border-image: linear-gradient(transparent, transparent) 1;
		padding: 1.25rem 0.5rem;
	}
	.cell::before {
		content: '';
		position: absolute;
		inset: 0.08rem;
		border: 0.0625rem solid;
		border-color: inherit;
		border-radius: inherit;
		background-color: color-mix(
			in srgb,
			var(--cell-fill, var(--matrix-card)),
			var(--matrix-extended-card) var(--matrix-extension-fill, 0%)
		);
		pointer-events: none;
	}
	.cell.empty-cell {
		--gc-viewport-contour-idle: color-mix(in srgb, var(--gc-color-text) 10%, transparent);
	}
	.cell:is(.empty-cell, .extending) {
		--cell-fill: color-mix(in srgb, var(--gc-color-panel) 65%, transparent);
	}
	.cell:hover:not(:disabled),
	.add :global(button:hover:not(:disabled)) {
		filter: none;
	}
	.cell.group-cell {
		--cell-fill: color-mix(in srgb, var(--gc-color-text) 4%, transparent);
		--gc-viewport-contour-idle: transparent;
	}
	.cell.custom-color {
		--cell-fill: color-mix(in srgb, var(--matrix-item-color) 16%, var(--matrix-card));
	}
	.cell.has-preview {
		--cell-fill: transparent;
	}
	.cell.video-cell {
		/* Keep video progress above the sibling thumbnail layer. */
		z-index: 1;
	}
	.cell.extending::before {
		--matrix-extension-fill: 100%;
	}
	.cell.extending:not([aria-selected='true'])::before {
		border-inline-start: 0.15rem solid var(--gc-color-focus);
	}
	.resizing-extend,
	.resizing-extend .cell,
	.extend-handle {
		cursor: ew-resize;
	}
	.extend-handles {
		position: absolute;
		z-index: 2;
		inset-inline-end: 0.15rem;
		inset-block-start: 50%;
		transform: translateY(-50%);
		display: flex;
		flex-direction: column;
		gap: 0.15rem;
		pointer-events: none;
	}
	.extend-handle {
		position: relative;
		width: 1.4rem;
		height: 1.65rem;
		display: grid;
		place-items: center;
		border-radius: 0.25rem;
		touch-action: none;
		background: var(--gc-color-focus);
		color: var(--gc-color-panel);
		opacity: 0;
		transition: opacity var(--matrix-extension-transition);
	}
	.extend-arrow {
		width: 1.25rem;
		height: 1.25rem;
		background: currentColor;
		mask-size: contain;
	}
	:global(.source-drop-zone:hover) .extend-handle,
	.extend-handle:is(:focus-visible, .active) {
		opacity: 1;
		pointer-events: auto;
	}
	.resizing-extend .extend-handle:not(.active) {
		opacity: 0;
		pointer-events: none;
	}
	.extend-count {
		position: absolute;
		inset-inline-end: calc(100% + 0.2rem);
		padding: 0.1rem 0.35rem;
		border-radius: 0.25rem;
		background: inherit;
		font-size: 0.8rem;
		font-weight: 650;
	}
	.cell[data-extend-preview] {
		--extend-preview-color: var(--gc-color-focus);
	}
	.cell[data-extend-preview='override'] {
		--extend-preview-color: var(--gc-color-warning);
	}
	.cell[data-extend-preview='removed'] {
		--extend-preview-color: var(--gc-color-border);
	}
	.extend-preview-fill {
		/* Keep the preview on each mounted Layer cell so retreat and cancel can fade out. */
		position: absolute;
		inset: 0.08rem;
		border-radius: inherit;
		border-block-end: 0.22rem solid transparent;
		background-color: color-mix(in srgb, var(--extend-preview-color, transparent) 20%, transparent);
		pointer-events: none;
		transition:
			background-color var(--matrix-extension-transition),
			border-block-end-color var(--matrix-extension-transition);
	}
	.cell:is([data-extend-preview='span'], [data-extend-preview='override']) .extend-preview-fill {
		border-block-end-color: var(--extend-preview-color);
	}
	.extend-preview-fill::after {
		content: '';
		position: absolute;
		inset: 0 0 -0.22rem;
		border-radius: inherit;
		border-block-end: 0.22rem dashed var(--gc-color-border);
		opacity: 0;
		transition: opacity var(--matrix-extension-transition);
	}
	.cell[data-extend-preview='removed'] .extend-preview-fill::after {
		opacity: 1;
	}
	.extension-tag {
		position: absolute;
		inset: 1.55rem 0.25rem auto;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 0.75em;
		font-weight: 600;
	}
	.extension-origin,
	.extension-warning {
		width: fit-content;
		max-width: calc(100% - 0.5rem);
		margin-inline: auto;
		padding-inline: 0.3rem;
		border-radius: 0.2rem;
		background: var(--gc-color-panel);
	}
	.extension-origin.with-warning {
		top: 2.55rem;
	}
	.extension-warning {
		color: var(--gc-color-warning);
	}
	.warning-icon {
		display: inline-block;
		width: 0.85em;
		height: 0.85em;
		background: currentColor;
		mask-size: contain;
		mask-repeat: no-repeat;
	}
	.source-label {
		--caption-bottom: calc(var(--matrix-playback-bottom) + var(--matrix-playback-height) + 0.05rem);
		--caption-height: calc(var(--preview-label-height) + 0.24rem - var(--caption-bottom));
		position: absolute;
		inset: auto 0.26rem var(--caption-bottom);
		padding-inline: 0.25rem;
		max-height: var(--caption-height);
		overflow: hidden;
		font-size: 0.8em;
		line-height: calc(var(--caption-height) / 2);
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		white-space: pre-line;
		text-wrap: balance;
		background: var(--gc-color-panel);
	}
	.source-label:empty {
		display: none;
	}
	.custom-color .source-label {
		background: color-mix(in srgb, var(--matrix-item-color) 20%, var(--gc-color-panel));
	}
	.add,
	.remove {
		position: absolute;
		z-index: 1;
		opacity: 0;
		pointer-events: none;
	}
	:global(.source-drop-zone:hover) .add,
	:global(.source-drop-zone:focus-within) .add,
	:global(.source-drop-zone:hover) .remove,
	:global(.source-drop-zone:focus-within) .remove {
		opacity: 1;
		pointer-events: auto;
	}
	.empty-icon {
		position: absolute;
		left: 50%;
		top: 50%;
		transform: translate(-50%, -50%);
		background: currentColor;
		mask-size: contain;
		width: 1.4rem;
		height: 1.4rem;
		opacity: 0.2;
	}
	:global(.source-drop-zone:hover) .empty-icon,
	:global(.source-drop-zone:focus-within) .empty-icon {
		opacity: 0;
	}
	.add {
		left: 50%;
		top: 50%;
		transform: translate(-50%, -50%);
		--gc-control-hover-background: transparent;
	}
	.remove {
		right: 0.25rem;
		top: 0.25rem;
	}
	.cell-controls {
		position: absolute;
		z-index: 1;
		left: 0.25rem;
		top: 0.25rem;
		display: flex;
		gap: 0.15rem;
	}
	.has-preview ~ :is(.cell-controls, .remove) {
		border-radius: 0.3rem;
		background: color-mix(in srgb, var(--gc-color-panel) 92%, transparent);
		box-shadow: var(--matrix-shadow);
	}
	:global([data-matrix-drop-position='inside']) {
		outline: 0.15rem solid var(--gc-color-focus);
		outline-offset: -0.2rem;
	}
	:global([data-matrix-drop='ColumnGroup'][data-matrix-drop-position='inside']) {
		--drop-tint: color-mix(in srgb, var(--gc-color-focus) 18%, transparent);
		background-image: linear-gradient(var(--drop-tint), var(--drop-tint));
	}
	.column-drop-guide {
		position: absolute;
		z-index: 7;
		pointer-events: none;
		width: 0.2rem;
		transform: translateX(-50%);
		border-radius: 0.1rem;
		background: var(--gc-color-focus);
		box-shadow: 0 0 0 1px var(--gc-color-panel);
	}
</style>
