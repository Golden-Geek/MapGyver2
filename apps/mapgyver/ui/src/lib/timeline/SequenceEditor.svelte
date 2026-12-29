<script module lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import type { WorkbenchSession } from 'golden_ui';

	// Timeline locks are workbench state, shared across Sequence Editor panels.
	const locksBySession = new WeakMap<WorkbenchSession, SvelteSet<string>>();
	function timelineLocks(session: WorkbenchSession) {
		let locks = locksBySession.get(session);
		if (!locks) {
			locks = new SvelteSet<string>();
			locksBySession.set(session, locks);
		}
		return locks;
	}
</script>

<script lang="ts">
	import {
		TimelineBlock,
		MarkerLane,
		TimelineRuler,
		TimelineTransport,
		snapTime,
		frameTime,
		timeAt,
		zoomAt,
		pixelAlignedOffset,
		pixelAlignedWidth,
		boundBlockTiming,
		dragBlockTiming,
		type BlockHandle,
		type BlockTiming,
		type TimeView
	} from 'golden_timeline_ui';
	import { onDestroy, tick, untrack } from 'svelte';
	import { cubicOut } from 'svelte/easing';
	import { Tween, prefersReducedMotion } from 'svelte/motion';
	import { SvelteMap } from 'svelte/reactivity';
	import SequenceFilmstrip from './SequenceFilmstrip.svelte';
	import SequenceAnimationLane from './SequenceAnimationLane.svelte';
	import SequenceWaveform from './SequenceWaveform.svelte';
	import { sequenceScrub } from './sequence-scrub.svelte';
	import { FilmstripCache } from './filmstrip-cache.svelte';
	import { mediaIcons } from '../icons/tree';
	import type { MediaKind } from '../media/generated/MediaKind';
	import { MEDIA_NAMESPACE } from '../media/generated/constants';
	import ClipLayoutBar from './ClipLayoutBar.svelte';
	import {
		clipRows,
		groupTiming,
		type ClipLayout,
		type Row,
		type DisplayBlock
	} from './clip-layout';
	import SequenceLayerRow from './SequenceLayerRow.svelte';
	import AnimationCurveNodeEditor from 'golden_ui/components/common/AnimationCurveNodeEditor.svelte';
	import {
		NodeAddButton,
		ContextMenu,
		type ContextMenuAnchor,
		type ContextMenuItem,
		readNodeDragPayload,
		resolveDragNode,
		registerCommandHandler,
		requestRemoveNodesById,
		type UiNodeDto
	} from 'golden_ui';
	import type { UiEditIntent, ParamValue } from 'golden_ui/types';
	import { sendPatchMetaIntent } from 'golden_ui/store/ui-intents';
	import { openLiveNumericEdit } from 'golden_ui/store/live-numeric-edit';
	import { getContainerColorForNode } from 'golden_ui/store/node-types';
	import { hasDesktopHost, openDesktopFileDialog } from 'golden_ui/host/desktop';
	import { mediaAssetDrop } from '../media/file-drop';
	import { buildOwnedMediaAddMenu } from '../media/add-menu';
	import { chooseNewMediaSource } from '../media/choose-source';
	import { useDocumentSelection } from '../selection.svelte';
	import type { MediaEdit } from '../media/generated/MediaEdit';
	import type { AnimationTarget } from '../media/generated/AnimationTarget';
	import magnetIcon from '../screens/icons/magnet.svg';
	import envelopeIcon from '../icons/nodes/curve-layer.svg';
	import animationRemoveIcon from '../icons/animation-remove.svg';
	import audioIcon from '../icons/nodes/audio-layer.svg';
	import { AUDIO_FILE_SUFFIXES } from '../media/generated/constants';
	import SourceDropZone from '../media/SourceDropZone.svelte';
	import { invokeMediaEdit } from '../media/operations';
	import { clipTrimEdges, overlapRanges, sameTiming, stableList } from './sequence-layout';
	import {
		audioBlock,
		audioLayer,
		clipBlock,
		clipLayer,
		genericBlock,
		isFileBlock,
		isFileLayer,
		mediaLayer,
		isPresetBlock,
		isPresetLayer,
		presetBlock
	} from './block-layers';
	import presetIcon from 'golden_ui/style/icons/node/preset.svg';
	type ParameterEdit = Extract<UiEditIntent, { kind: 'setParam' }>;
	type EditPhase = 'drag' | 'commit' | 'cancel';
	let { sequence, session }: { sequence: UiNodeDto; session: WorkbenchSession } = $props();
	const selectedId = $derived(session.selectedNodeId);
	function select(node: UiNodeDto) {
		session.selectNode(node.node_id);
	}
	const children = (node: UiNodeDto) =>
		node.children.map((id) => session.getNodeData(id)).filter((n): n is UiNodeDto => !!n);
	const param = (node: UiNodeDto, key: string) => children(node).find((n) => n.decl_id === key);
	const blockParameter = (block: UiNodeDto, key: string) => {
		const parameters = param(block, 'parameters');
		return parameters && param(parameters, 'parameters/' + key);
	};
	const timingNode = (block: UiNodeDto) =>
		blockParameter(block, 'timing') ?? param(block, 'timing') ?? block;
	function read(node: UiNodeDto, key: string) {
		const child = param(node, key);
		return child?.data.kind === 'parameter'
			? (session.editOperations.get(child.node_id, child.uuid) ?? child.data.param.value)
			: null;
	}
	function audioFile(block: UiNodeDto) {
		const file = blockParameter(block, 'file')?.data;
		return file?.kind === 'parameter' && file.param.value.kind === 'file'
			? file.param.value.value
			: '';
	}
	function scalar(node: UiNodeDto, key: string, fallback = 0) {
		const value = read(node, key);
		return value?.kind === 'float' || value?.kind === 'int' ? value.value : fallback;
	}
	function flag(key: string) {
		const value = read(sequence, key);
		return value?.kind === 'bool' && value.value;
	}
	let camera = $state<TimeView | null>(null);
	let shortcutFrom = $state.raw<TimeView | null>(null);
	const shortcutMotion = new Tween(1, { duration: 180, easing: cubicOut });
	onDestroy(() => void shortcutMotion.set(1, { duration: 0 }));
	let rulerGeneration = $state(0);
	let ruler = $state<HTMLDivElement>();
	let magnet = $state(true);
	let ripple = $state(false);
	const cueTiming = $derived(
		sequence.creatable_user_items?.some((item) => item.node_type === clipLayer) ?? false
	);
	let spatialClips = $state.raw(new Set<number>());
	function below(id: number, parent: number) {
		let current: number | undefined = id;
		while (current != null) {
			if (current === parent) return true;
			current = session.graph.state.parentById.get(current);
		}
		return false;
	}
	$effect(() => {
		const selected = selectedId;
		const owner = session.graph.state.parentById.get(sequence.node_id);
		spatialClips = new Set();
		if (
			!cueTiming ||
			owner == null ||
			selected == null ||
			selected === owner ||
			!below(selected, owner) ||
			isInSequence(selected)
		)
			return;
		let disposed = false;
		untrack(
			() =>
				void session
					.invokeAppOperation(
						{
							kind: 'invokeAppOperation',
							namespace: 'mapgyver.media',
							operation: 'spatialScene',
							payload: { media: owner }
						},
						undefined,
						{ activity: 'background' }
					)
					.then((result) => {
						if (disposed) return;
						const links =
							(result as { motion?: { links: number[][] } } | null)?.motion?.links ?? [];
						spatialClips = new Set(
							links.filter(([, , field]) => below(field, selected)).map(([clip]) => clip)
						);
					})
					.catch(() => {})
		);
		return () => {
			disposed = true;
		};
	});
	const animationVisibility = new SvelteMap<string, boolean>();
	const animationHeights = new SvelteMap<string, number>();
	const animationLanes = (block: UiNodeDto) =>
		children(block).filter((node) => node.node_type === 'mapgyver.sequence.animation');
	const animationShown = (block: UiNodeDto, lane: string) =>
		animationVisibility.get(lane) ??
		(block.node_type === clipBlock && selectedId != null && below(selectedId, block.node_id));
	$effect(() => {
		void session.projectGeneration;
		untrack(() => {
			animationVisibility.clear();
			animationHeights.clear();
		});
	});

	let folded = $state<string[]>([]);
	let minimized = $state<string[]>([]);
	const rowDragType = 'application/x-mapgyver-sequence-layer';
	type DropZone = 'before' | 'after' | 'inside';
	type RowDropZone = DropZone | 'after-group';
	let dragged = $state<UiNodeDto | null>(null);
	let rowDrop = $state<{ uuid: string; zone: RowDropZone } | null>(null);
	let message = $state('');
	let editor = $state<HTMLDivElement>();
	const selection = useDocumentSelection();
	let menu = $state<{
		anchor: ContextMenuAnchor;
		items: ContextMenuItem[];
		trigger?: HTMLElement;
	} | null>(null);
	let menuOpen = $state(false);
	const lockedLayers = $derived(timelineLocks(session));
	function isTimelineLocked(id: number | undefined): boolean {
		while (id != null && id !== sequence.node_id) {
			const node = session.getNodeData(id);
			if (node && lockedLayers.has(node.uuid)) return true;
			id = session.graph.state.parentById.get(id);
		}
		return false;
	}
	function toggleLayerLock(node: UiNodeDto) {
		if (isTimelineLocked(session.graph.state.parentById.get(node.node_id))) return;
		if (!lockedLayers.delete(node.uuid)) lockedLayers.add(node.uuid);
		menuOpen = false;
	}
	$effect(() => {
		const unregister = (
			['edit.deleteSelection', 'edit.cut', 'edit.duplicate', 'edit.paste'] as const
		).map((command) =>
			registerCommandHandler(
				command,
				() =>
					!!editor?.contains(document.activeElement) &&
					session.selectedNodesIds.some(isTimelineLocked),
				// Let focused controls handle their own shortcuts before guarding graph edits.
				{ priority: 100 }
			)
		);
		return () => unregister.forEach((remove) => remove());
	});
	function clearOnBackground(event: PointerEvent) {
		const target = event.target;
		if (event.button !== 0 || !editor || !(target instanceof Element)) return;
		// A clip selection also identifies a scene object in the 3D Editor.
		if (cueTiming && target.closest('[data-spatial-editor], [data-panel-type="sceneEditor"]'))
			return;
		const inside = editor.contains(target);
		const belongsHere = selectedId != null && isInSequence(selectedId);
		if (!belongsHere || (!inside && !target.closest('[data-panel-id], [role="tab"]'))) return;
		if (target.closest('[data-sequence-layer-row]')) return;
		if (
			!target.closest('[role="tab"]') &&
			target.closest(
				'button,input,select,textarea,canvas,[role="slider"],[role="separator"],[role="menu"],.block,.marker'
			)
		)
			return;
		if (!inside && target.closest('.inspector,[data-panel-id="inspector"]')) return;
		session.clearSelection();
	}
	function isInSequence(id: number) {
		let node: number | undefined = id;
		while (node != null) {
			if (node === sequence.node_id) return true;
			node = session.graph.state.parentById.get(node);
		}
		return false;
	}

	const duration = $derived(scalar(sequence, 'duration_ms', 30000));
	const scrub = sequenceScrub(
		() => session,
		() => sequence,
		(error) => (message = error)
	);
	const position = $derived(scrub.position ?? scalar(sequence, 'position_ms'));
	const fps = $derived(scalar(sequence, 'fps', 60));
	const playing = $derived(flag('playing'));
	const movingView = $derived.by(() => {
		const destination = camera ?? { start: 0, end: duration };
		const progress = shortcutMotion.current;
		return shortcutFrom && progress < 1
			? {
					start: shortcutFrom.start + (destination.start - shortcutFrom.start) * progress,
					end: shortcutFrom.end + (destination.end - shortcutFrom.end) * progress
				}
			: destination;
	});
	const view = $derived(
		movingView.start < duration
			? { start: movingView.start, end: Math.min(movingView.end, duration) }
			: { start: 0, end: duration }
	);
	type Cue = {
		id: string;
		time: number;
		label: string;
		renameable: boolean;
		action?: 'Pause' | 'Jump';
		target?: string;
	};
	const stableCues = stableList<Cue>(
		(a, b) =>
			a.id === b.id &&
			a.time === b.time &&
			a.label === b.label &&
			a.renameable === b.renameable &&
			a.action === b.action &&
			a.target === b.target
	);
	const cueManager = $derived(
		children(sequence).find((n) => n.node_type === 'golden.timeline.cues') ?? sequence
	);
	function cueLabel(node: UiNodeDto) {
		const label = node.meta.label;
		if (!cueTiming || !/^Cue(?: \d+)?$/.test(label)) return label;
		const settings = param(node, 'extension_settings');
		if (settings)
			for (const field of children(settings)) {
				const value = field.data.kind === 'parameter' ? field.data.param.value : null;
				if (value?.kind !== 'str' || !value.value.trim()) continue;
				const title = value.value
					.trim()
					.split(/[\n!?;]|\.\s/)[0]
					.replace(/\.$/, '')
					.replace(/\s+/g, ' ');
				const chars = Array.from(title);
				if (title) return chars.length > 44 ? chars.slice(0, 43).join('') + '…' : title;
			}
		return label;
	}
	const cues = $derived(
		stableCues(
			children(cueManager)
				.filter((n) => n.node_type === 'golden.timeline.cue')
				.map((n) => {
					const action = read(n, 'action');
					const target = read(n, 'target');
					return {
						id: n.uuid,
						time: scalar(n, 'time_ms'),
						label: cueLabel(n),
						renameable: n.meta.user_permissions.can_edit_name,
						action:
							action?.kind === 'enum' && (action.value === 'Pause' || action.value === 'Jump')
								? (action.value as 'Pause' | 'Jump')
								: undefined,
						target: target?.kind === 'reference' ? target.uuid : undefined
					};
				})
				// Paint later cues above long labels that extend past their start.
				.sort((a, b) => a.time - b.time)
		)
	);
	const stableRows = stableList<Row>(
		(a, b) =>
			a.node === b.node &&
			a.parent === b.parent &&
			a.blocks.length === b.blocks.length &&
			a.blocks.every(
				(block, index) =>
					block.node === b.blocks[index].node && sameTiming(block.timing, b.blocks[index].timing)
			)
	);
	const sourceRows = $derived.by(() => {
		const result: Row[] = [];
		function walk(parent: UiNodeDto) {
			for (const node of children(parent)) {
				const group = node.node_type === 'golden.timeline.group';
				if (!group && node.user_item_kind !== 'golden.timeline.layer') continue;
				const blocks = children(node)
					.filter(
						(n) =>
							n.node_type === genericBlock ||
							n.node_type === clipBlock ||
							isPresetBlock(n.node_type) ||
							isFileBlock(n.node_type)
					)
					.map((block) => {
						const n = timingNode(block);
						return {
							node: block,
							timing: {
								start: scalar(n, 'start_ms'),
								length: scalar(n, 'length_ms', 1000),
								offset: scalar(n, 'offset_ms'),
								fadeIn: scalar(n, 'fade_in_ms'),
								fadeOut: scalar(n, 'fade_out_ms')
							}
						};
					});
				result.push({ node, parent: parent.node_id, group, blocks });
				if (group) walk(node);
			}
		}
		walk(sequence);
		return stableRows(result);
	});
	const sequenceId = $derived(sequence.uuid);
	let layout = $state.raw<ClipLayout | null>(null);
	let detail = $state(false);
	$effect(() => {
		const id = sequenceId;
		void session.projectGeneration;
		layout = null;
		detail = false;
		if (!cueTiming) return;
		let current = true;
		untrack(
			() =>
				void session
					.invokeAppOperation(
						{
							kind: 'invokeAppOperation',
							namespace: MEDIA_NAMESPACE,
							operation: 'clipLayout',
							payload: { sequence: id }
						},
						undefined,
						{ activity: 'background' }
					)
					.then((value) => {
						if (current) layout = value as ClipLayout | null;
					})
					.catch((error) => {
						if (current) message = String(error);
					})
		);
		return () => {
			current = false;
		};
	});
	const presentation = $derived(
		clipRows(sourceRows, cues, layout, detail, {
			children,
			find: (uuid) => session.graph.state.nodesById.getByUuid(uuid),
			locked: isTimelineLocked
		})
	);
	const rows = $derived(presentation.rows);
	function selectedGroup(items: UiNodeDto[]) {
		const ids = session.selectedNodesIds;
		return ids.length === items.length && items.every((n) => ids.includes(n.node_id));
	}
	const selectedClips = $derived.by(() => {
		if (!layout) return [];
		for (const row of rows)
			for (const { members } of row.blocks) {
				if (!members) continue;
				const nodes = members.map((m) => m.node);
				if (selectedGroup(nodes) && nodes.every((n) => !isTimelineLocked(n.node_id))) return nodes;
			}
		return [];
	});
	async function toggleCombined(nodes: UiNodeDto[]) {
		if (!nodes.length || nodes.some((n) => isTimelineLocked(n.node_id) || !n.meta.can_be_disabled))
			return;
		const enabled = !nodes[0].meta.enabled;
		const id = crypto.randomUUID();
		try {
			await session.sendIntent({
				kind: 'beginEdit',
				client_edit_id: id,
				label: enabled ? 'Enable selection' : 'Disable selection'
			});
			try {
				await session.sendIntents(
					nodes.map((n) => ({ kind: 'patchMeta', node: n.node_id, patch: { enabled } }))
				);
			} finally {
				await session.sendIntent({ kind: 'endEdit', client_edit_id: id });
			}
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	const rowsByParent = $derived(Map.groupBy(rows, (row) => row.parent));
	function startRowDrag(event: DragEvent, node: UiNodeDto) {
		if (!event.dataTransfer || isTimelineLocked(node.node_id)) return;
		dragged = node;
		event.dataTransfer.setData(rowDragType, node.uuid);
		event.dataTransfer.effectAllowed = 'move';
	}
	function clearRowDrag() {
		dragged = null;
		rowDrop = null;
	}
	function rowDropZoneAt(event: DragEvent, row: Row): DropZone {
		const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
		const fraction = (event.clientY - bounds.top) / bounds.height;
		return row.group && fraction >= 1 / 3 && fraction <= 2 / 3
			? 'inside'
			: fraction < 0.5
				? 'before'
				: 'after';
	}
	function rowDropOwner(source: UiNodeDto, row: Row, zone: RowDropZone) {
		if (row.sources || source.node_id === row.node.node_id || isTimelineLocked(source.node_id))
			return;
		const owner = zone === 'inside' ? row.node : session.getNodeData(row.parent);
		if (!owner || isTimelineLocked(owner.node_id)) return;
		for (
			let id: number | undefined = owner.node_id;
			id != null;
			id = session.graph.state.parentById.get(id)
		) {
			if (id === source.node_id) return;
			if (id === sequence.node_id) return owner;
		}
	}
	function rowDragOver(event: DragEvent, row: Row, zone: RowDropZone = rowDropZoneAt(event, row)) {
		if (!dragged || !event.dataTransfer?.types.includes(rowDragType)) return;
		if (!rowDropOwner(dragged, row, zone)) {
			rowDrop = null;
			return;
		}
		event.preventDefault();
		event.dataTransfer.dropEffect = 'move';
		rowDrop = { uuid: row.node.uuid, zone };
	}
	function leaveRow(event: DragEvent, uuid: string, groupEnd = false) {
		if (
			rowDrop?.uuid === uuid &&
			(rowDrop.zone === 'after-group') === groupEnd &&
			event.currentTarget instanceof HTMLElement &&
			!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))
		)
			rowDrop = null;
	}
	function dropRow(event: DragEvent, row: Row, zone: RowDropZone = rowDropZoneAt(event, row)) {
		const source = dragged;
		if (!source || event.dataTransfer?.getData(rowDragType) !== source.uuid) return;
		clearRowDrag();
		const owner = rowDropOwner(source, row, zone);
		if (!owner) return;
		event.preventDefault();
		const siblings = owner.children.filter((id) => id !== source.node_id);
		const previous =
			zone === 'inside'
				? siblings.at(-1)
				: zone === 'before'
					? siblings[siblings.indexOf(row.node.node_id) - 1]
					: row.node.node_id;
		if (zone === 'inside') {
			folded = folded.filter((id) => id !== row.node.uuid);
			minimized = minimized.filter((id) => id !== row.node.uuid);
		}
		void send({
			kind: 'moveNode',
			node: source.node_id,
			new_parent: owner.node_id,
			new_prev_sibling: previous
		});
	}
	const mediaDurations = new SvelteMap<string, number>();
	const mediaKinds = new SvelteMap<string, MediaKind>();
	const edges = $derived(
		rows.flatMap((row) =>
			row.blocks.map(({ node, timing }) => {
				const { start, length } = boundBlockTiming(timing, mediaDurations.get(node.uuid), fps);
				return { id: node.uuid, start, end: start + length };
			})
		)
	);
	function curveKeys(curve: UiNodeDto) {
		return children(curve)
			.filter((key) => key.node_type === 'animation_curve_key')
			.map((key) => ({ id: key.uuid, nodeId: key.node_id, time: 1000 * scalar(key, 'position') }));
	}
	const keyTimes = $derived(
		rows.flatMap(({ node }) => {
			const curve = node.node_type === 'golden.timeline.curve' ? param(node, 'curve') : null;
			return curve ? curveKeys(curve).map(({ time }) => time) : [];
		})
	);
	const targets = (exclude: string) =>
		[
			...cues.filter((c) => c.id !== exclude).map((c) => c.time),
			...rows
				.filter((r) => r.node.node_type === 'golden.timeline.triggers')
				.flatMap((r) =>
					markers(r.node)
						.filter((m) => m.id !== exclude)
						.map((m) => m.time)
				),
			0,
			duration,
			...edges.filter((e) => e.id !== exclude).flatMap((e) => [e.start, e.end])
		].sort((a, b) => a - b);
	const seekTargets = $derived(
		[...targets(''), ...keyTimes]
			.filter((time) => time >= view.start && time <= view.end)
			.sort((a, b) => a - b)
	);
	const filmstrips = new FilmstripCache();
	const editingClips = new SvelteSet<string>();
	onDestroy(() => filmstrips.destroy());
	function overlaps(row: Row) {
		return overlapRanges(
			row.blocks.map(({ node, timing }) =>
				boundBlockTiming(timing, mediaDurations.get(node.uuid), fps)
			),
			view
		);
	}
	let width = $state(0);
	let pixelRatio = $state(1);
	const layerParent = $derived(
		rows.find((row) => row.group && row.node.node_id === selectedId)?.node ?? sequence
	);
	const choices = $derived(
		(layerParent.creatable_user_items ?? []).filter(
			(item) =>
				item.item_kind === 'golden.timeline.layer' || item.item_kind === 'golden.timeline.group'
		)
	);
	function addLayer(type: string) {
		create(layerParent, type);
	}
	function addBlockAt(layer: UiNodeDto, event: MouseEvent) {
		if ((event.target as Element).closest('.block')) return;
		const start = positionAt(event);
		if (start != null)
			create(
				layer,
				layer.node_type === clipLayer ? clipBlock : presetBlock,
				'timing/start_ms',
				start
			);
	}
	function dropPreset(layer: UiNodeDto, event: DragEvent) {
		if (!isPresetLayer(layer.node_type) || isTimelineLocked(layer.node_id) || session.hasActiveEditSession)
			return;
		const graph = session.graph.state;
		const preset = resolveDragNode(graph, readNodeDragPayload(event), session);
		if (preset?.node_type !== 'preset') return;
		event.preventDefault();
		event.stopPropagation();
		if (event.type === 'dragover') {
			if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
			return;
		}
		const value = { kind: 'reference' as const, uuid: preset.uuid, relative_path_from_root: [] };
		const target = (event.target as Element).closest<HTMLElement>('[data-preset-block]');
		const block = graph.nodesById.getByUuid(target?.dataset.presetBlock ?? '');
		if (block) {
			if (isPresetBlock(block.node_type) && layer.children.includes(block.node_id)) {
				void send(set(block, 'preset', value));
			}
			return;
		}
		const position = positionAt(event);
		if (position == null) return;
		const start = Math.min(position, duration - 1000 / fps);
		void send({
			kind: 'createUserItem',
			parent: layer.node_id,
			node_type: presetBlock,
			initial_params: [
				{ decl_id: 'preset', value },
				{ decl_id: 'timing/start_ms', value: { kind: 'float', value: frameTime(start, fps) } },
				{
					decl_id: 'timing/length_ms',
					value: { kind: 'float', value: frameTime(Math.min(1000, duration - start), fps) }
				}
			]
		});
	}
	function blockLabel(block: DisplayBlock) {
		const label = block.title ?? block.node.meta.label;
		if (isPresetBlock(block.node.node_type)) {
			const reference = read(block.node, 'preset');
			if (reference?.kind === 'reference') {
				const name = session.graph.state.nodesById.getByUuid(reference.uuid)?.meta.label;
				if (name) return label === 'Preset Block' || label === name ? name : `${label} · ${name}`;
			}
		}
		return label;
	}
	function set(node: UiNodeDto, key: string, value: ParamValue): ParameterEdit {
		const parameter = param(node, key);
		if (!parameter) throw Error('Missing timeline parameter ' + key);
		return { kind: 'setParam', node: parameter.node_id, value, behaviour: 'Append' };
	}
	async function send(intent: UiEditIntent) {
		try {
			const selectCreated =
				cueTiming && intent.kind === 'createUserItem' ? selection.capture() : null;
			await session.sendIntent(intent, (acks) => {
				const created = acks.find((ack) => ack.success && ack.created_node)?.created_node;
				if (created) selectCreated?.(created.uuid);
			});
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	function create(parent: UiNodeDto, type: string, key?: string, time = position, flagY?: number) {
		if (isTimelineLocked(parent.node_id)) return;
		const clip = type === clipBlock || isPresetBlock(type);
		if (clip) time = Math.min(time, duration - 1000 / fps);
		void send({
			kind: 'createUserItem',
			parent: parent.node_id,
			node_type: type,
			initial_params: [
				...(key
					? [{ decl_id: key, value: { kind: 'float' as const, value: frameTime(time, fps) } }]
					: []),
				...(clip
					? [
							{
								decl_id: 'timing/length_ms',
								value: {
									kind: 'float' as const,
									value: frameTime(Math.min(1000, duration - time), fps)
								}
							}
						]
					: []),
				...(flagY !== undefined
					? [{ decl_id: 'flag_y', value: { kind: 'float' as const, value: flagY } }]
					: [])
			]
		});
	}
	function positionAt(event: MouseEvent, area = event.currentTarget as HTMLElement) {
		const rect = area.getBoundingClientRect();
		if (!rect.width) return null;
		const fraction = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
		const span = view.end - view.start;
		const time = view.start + fraction * span;
		return frameTime(magnet ? snapTime(time, targets(''), (7 * span) / rect.width) : time, fps);
	}
	async function authorMedia(edit: MediaEdit, pickSource = false) {
		const target = 'layer' in edit ? edit.layer : 'block' in edit ? edit.block : null;
		if (target && isTimelineLocked(session.graph.state.nodesById.getByUuid(target)?.node_id))
			return;
		try {
			const selectCreated = selection.capture();
			const result = await invokeMediaEdit(session, edit);
			if (result.kind === 'SequenceBlockCreated' || result.kind === 'SequenceAudioBlockCreated') {
				selectCreated(result.block);
				if (pickSource && result.kind === 'SequenceBlockCreated')
					void chooseNewMediaSource(session, result.media);
			}
			message = '';
			return result;
		} catch (error) {
			message = String(error);
		}
	}
	function dropSource(layer: UiNodeDto, source: string, event: DragEvent) {
		const start_ms = positionAt(event);
		if (start_ms != null)
			void authorMedia({
				kind: 'DropSequenceSource',
				layer: layer.uuid,
				source,
				start_ms,
				copy: event.altKey
			});
	}
	function showMediaMenu(layer: UiNodeDto, event: MouseEvent) {
		const start_ms = positionAt(event);
		if (start_ms == null) return;
		event.preventDefault();
		event.stopPropagation();
		const generation = session.snapshotGeneration;
		const items = buildOwnedMediaAddMenu(session, (mediaType) => {
			if (
				generation === session.snapshotGeneration &&
				session.graph.state.nodesById.getByUuid(layer.uuid)
			)
				void authorMedia(
					{ kind: 'CreateSequenceMedia', layer: layer.uuid, media_type: mediaType, start_ms },
					true
				);
		});
		menu = { anchor: { kind: 'point', x: event.clientX, y: event.clientY }, items };
		menuOpen = true;
	}
	let menuRequest = 0;
	function focusBlock(uuid: string) {
		editor
			?.querySelector(`[data-sequence-block="${uuid}"] [data-block-label]`)
			?.closest<HTMLButtonElement>('button')
			?.focus();
	}
	function hideAnimation(block: string, lane: string) {
		animationVisibility.set(lane, false);
		focusBlock(block);
	}
	function parameterItems(
		block: UiNodeDto,
		rows: AnimationTarget[],
		generation: number
	): ContextMenuItem[] {
		type Group = { items: ContextMenuItem[]; groups: Map<string, Group> };
		const root: Group = { items: [], groups: new Map() };
		const current = () =>
			session.projectGeneration === generation &&
			session.graph.state.nodesById.getByUuid(block.uuid)?.node_id === block.node_id &&
			!isTimelineLocked(block.node_id);
		for (const row of rows) {
			let group = root;
			for (const label of row.path) {
				let child = group.groups.get(label);
				if (!child) {
					child = { items: [], groups: new Map() };
					group.groups.set(label, child);
					group.items.push({ label, submenu: child.items });
				}
				group = child;
			}
			const lane = row.lane;
			const shown = lane != null && animationShown(block, lane);
			group.items.push({
				label: row.label,
				icon: lane ? envelopeIcon : undefined,
				hint: lane ? (shown ? 'Visible' : 'Hidden') : undefined,
				title: lane ? (shown ? 'Hide animation lane' : 'Show animation lane') : 'Add animation',
				color: lane ? 'var(--gc-color-selection)' : undefined,
				action: async () => {
					if (!current()) return;
					if (lane && shown) {
						hideAnimation(block.uuid, lane);
						return;
					}
					try {
						const result = lane
							? undefined
							: await authorMedia({
									kind: 'AddSequenceAnimation',
									block: block.uuid,
									parameter: row.parameter
								});
						const id =
							lane ?? (result?.kind === 'SequenceAnimationAdded' ? result.lane : undefined);
						if (!id || !current()) return;
						animationVisibility.set(id, true);
						await tick();
						const panel = editor?.querySelector(`[data-sequence-animation-lane="${id}"]`);
						(
							panel?.querySelector<HTMLElement>('canvas') ?? panel?.querySelector('button')
						)?.focus();
					} catch (error) {
						message = String(error);
					}
				}
			});
			if (lane)
				group.items.push({
					label: `Remove ${row.label} animation`,
					icon: animationRemoveIcon,
					action: async () => {
						if (!current()) return;
						await authorMedia({ kind: 'RemoveSequenceAnimation', block: block.uuid, lane });
					}
				});
		}
		return root.items;
	}

	async function showBlockLayerMenu(layer: UiNodeDto, event: MouseEvent) {
		if (isTimelineLocked(layer.node_id) || event.defaultPrevented) return;
		const blockUuid = (event.target as Element).closest<HTMLElement>('[data-sequence-block]')
			?.dataset.sequenceBlock;
		if (!blockUuid && layer.node_type === clipLayer) return;
		const request = ++menuRequest;
		if (!blockUuid && layer.node_type !== audioLayer) {
			showMediaMenu(layer, event);
			return;
		}
		event.preventDefault();
		event.stopPropagation();
		const anchor = { kind: 'point' as const, x: event.clientX, y: event.clientY };
		if (!blockUuid) {
			const start = positionAt(event);
			if (start == null) return;
			menu = {
				anchor,
				items: [
					{ label: 'Add Audio File', icon: audioIcon, action: () => void pickFile(layer, start) }
				]
			};
			menuOpen = true;
			return;
		}
		const block = session.graph.state.nodesById.getByUuid(blockUuid);
		const project = session.projectGeneration;
		if (!block || project == null) return;
		select(block);
		menu = {
			anchor,
			items: [
				{ label: 'Animate', icon: envelopeIcon, submenu: [{ label: 'Loading…', disabled: true }] }
			]
		};
		menuOpen = true;
		try {
			const result = await invokeMediaEdit(session, {
				kind: 'InspectSequenceAnimations',
				block: block.uuid
			});
			if (
				request !== menuRequest ||
				!menuOpen ||
				session.projectGeneration !== project ||
				result.kind !== 'SequenceAnimations'
			)
				return;
			const items = parameterItems(block, result.targets, project);
			menu = {
				anchor,
				items: [
					{
						label: 'Animate',
						icon: envelopeIcon,
						submenu: items.length ? items : [{ label: 'No animatable parameters', disabled: true }]
					}
				]
			};
		} catch (error) {
			if (request === menuRequest && menuOpen) {
				menu = {
					anchor,
					items: [
						{
							label: 'Animate',
							icon: envelopeIcon,
							submenu: [{ label: 'Parameters unavailable', disabled: true }]
						}
					]
				};
				message = String(error);
			}
		}
	}
	function chooseBlockFile(layer: UiNodeDto, event: MouseEvent) {
		if (event.target !== event.currentTarget) return;
		const start_ms = positionAt(event);
		if (start_ms != null) void pickFile(layer, start_ms);
	}
	const audioFilter = { allowedExtensions: [...AUDIO_FILE_SUFFIXES], filterLabel: 'Audio Files' };
	async function pickFile(layer: UiNodeDto, start_ms: number) {
		if (isTimelineLocked(layer.node_id)) return;
		const project = session.projectGeneration;
		const path = await openDesktopFileDialog(
			layer.node_type === audioLayer
				? { title: 'Choose Timeline Audio File', ...audioFilter }
				: { title: 'Choose Timeline Media File' }
		);
		if (
			path &&
			session.projectGeneration === project &&
			session.graph.state.nodesById.getByUuid(layer.uuid)
		)
			await authorMedia({ kind: 'DropSequenceFile', layer: layer.uuid, path, start_ms });
	}
	async function chooseReplacementFile(node: UiNodeDto) {
		if (!hasDesktopHost() || isTimelineLocked(node.node_id)) return;
		const block = node.uuid;
		const audio = node.node_type === audioBlock;
		const project = session.projectGeneration;
		const current = () =>
			session.projectGeneration === project &&
			session.graph.state.nodesById.getByUuid(block)?.node_type === node.node_type;
		try {
			if (!audio) {
				const source = await invokeMediaEdit(session, { kind: 'InspectSequenceBlock', block });
				if (!current() || source.kind !== 'SequenceBlock' || !source.video) return;
			}
			const path = await openDesktopFileDialog(
				audio ? { title: 'Replace Audio File', ...audioFilter } : { title: 'Replace Video File' }
			);
			if (path && current()) await authorMedia({ kind: 'ReplaceSequenceFile', block, path });
		} catch (error) {
			if (current()) message = String(error);
		}
	}
	function assetDestination(layer: UiNodeDto, area: HTMLDivElement, event: DragEvent) {
		const start_ms = positionAt(event, area);
		return start_ms == null
			? null
			: mediaAssetDrop(
					{
						bounds: area,
						label: layer.node_type === audioLayer ? 'Add audio block' : 'Add media block',
						action: 'add'
					},
					async (input) => {
						const destination = { layer: layer.uuid, start_ms };
						await authorMedia(
							'shader' in input
								? { kind: 'DropSequenceShader', ...destination, shader: input.shader }
								: { kind: 'DropSequenceFile', ...destination, path: input.path }
						);
					}
				);
	}
	onDestroy(() => scrub.seek(0, 'cancel'));
	// Golden owns scrubbing and range zoom. The editor adds its own Shift snap targets
	// and distinguishes a ruler context click from Golden's right-button drag.
	let shiftScrub = false;
	let rulerPress: {
		id: number;
		x: number;
		y: number;
		time: number;
		scale: HTMLElement;
		dragged: boolean;
	} | null = null;
	function readScrubModifier(event: PointerEvent) {
		shiftScrub = event.shiftKey && (event.button === 0 || (event.buttons & 1) !== 0);
	}
	function seekFromHeader(value: number, phase: 'drag' | 'commit' | 'cancel') {
		if (phase !== 'cancel' && shiftScrub && width) {
			value = Math.max(
				0,
				Math.min(
					duration,
					frameTime(snapTime(value, seekTargets, (7 * (view.end - view.start)) / width), fps)
				)
			);
		}
		if (phase !== 'drag') shiftScrub = false;
		scrub.seek(value, phase);
	}
	function changeDuration(value: number) {
		void editTogether('Edit sequence duration', [
			set(sequence, 'duration_ms', { kind: 'float', value })
		]);
	}
	function editDuration(value: number, phase: EditPhase) {
		if (phase !== 'drag' && !liveEdits.has(sequence.uuid)) {
			if (phase === 'commit') changeDuration(value);
			return;
		}
		editLive(sequence.uuid, 'Edit sequence duration', sequence, { duration_ms: value }, phase);
	}
	function startRulerMenu(event: PointerEvent) {
		const scale = (event.target as Element).closest<HTMLElement>(
			'[aria-label="Sequence playhead"]'
		);
		if (!scale) return;
		menuOpen = false;
		if (event.button !== 2 || rulerPress) return;
		const rect = scale.getBoundingClientRect();
		if (!rect.width) return;
		const time = timeAt(view, (event.clientX - rect.left) / rect.width);
		rulerPress = {
			id: event.pointerId,
			x: event.clientX,
			y: event.clientY,
			time,
			scale,
			dragged: false
		};
	}
	function moveRulerMenu(event: PointerEvent) {
		if (
			rulerPress?.id === event.pointerId &&
			Math.hypot(event.clientX - rulerPress.x, event.clientY - rulerPress.y) >= 4
		)
			rulerPress.dragged = true;
	}
	function finishRulerMenu(event: PointerEvent) {
		if (rulerPress?.id !== event.pointerId) return;
		moveRulerMenu(event);
		const { x, y, time, scale, dragged } = rulerPress;
		rulerPress = null;
		if (!dragged) showRulerMenu(scale, x, y, time);
	}
	function cancelRulerMenu(event: PointerEvent) {
		if (rulerPress?.id === event.pointerId) rulerPress = null;
	}
	function showRulerMenu(trigger: HTMLElement, x: number, y: number, time: number) {
		const end = Math.max(1000 / fps, frameTime(time, fps));
		const generation = session.snapshotGeneration;
		menu = {
			anchor: { kind: 'point', x, y },
			// Some platforms dispatch contextmenu after pointerup. That native event
			// belongs to this same click, so it must not dismiss the menu we just opened.
			trigger,
			items: [
				{
					label: 'Set end here',
					action: () => {
						if (generation === session.snapshotGeneration) changeDuration(end);
					}
				}
			]
		};
		menuOpen = true;
	}
	function action(kind: 'previous' | 'next' | 'play' | 'pause' | 'stop' | 'loop' | 'magnet') {
		if (kind === 'magnet') {
			magnet = !magnet;
			return;
		}
		const field =
			kind === 'previous'
				? 'previous_cue'
				: kind === 'next'
					? 'next_cue'
					: kind === 'loop'
						? 'looping'
						: kind;
		void send(
			set(
				sequence,
				field,
				kind === 'loop' ? { kind: 'bool', value: !flag('looping') } : { kind: 'trigger' }
			)
		);
	}
	function transportKey(event: KeyboardEvent) {
		const target = event.target;
		if (
			event.key !== ' ' ||
			event.defaultPrevented ||
			event.isComposing ||
			event.altKey ||
			event.ctrlKey ||
			event.metaKey ||
			event.shiftKey ||
			(target instanceof HTMLElement && target.isContentEditable) ||
			(target instanceof Element &&
				target.closest('button, input, select, textarea, a[href], [role="button"], [role="menu"]'))
		)
			return;
		event.preventDefault();
		if (!event.repeat) action(playing ? 'pause' : 'play');
	}
	const curveSelections = new Map<string, { keys: number[]; segments: number[] }>();
	function frameSelection(focused: HTMLElement) {
		const selected = new Set(session.selectedNodesIds);
		const curveRow =
			focused instanceof HTMLCanvasElement
				? focused.closest('[data-sequence-layer-row]')?.getAttribute('data-sequence-layer-row')
				: null;
		const curveSelection = curveRow ? curveSelections.get(curveRow) : undefined;
		if (!selected.size && !curveSelection) return;
		const inSelection = (id: number | undefined) => {
			while (id != null && id !== sequence.node_id) {
				if (selected.has(id)) return true;
				id = session.graph.state.parentById.get(id);
			}
			return false;
		};
		let start = Infinity;
		let end = -Infinity;
		function include(from: number, to = from) {
			if (to < 0 || from > duration) return;
			start = Math.min(start, Math.max(0, from));
			end = Math.max(end, Math.min(duration, to));
		}
		if (!curveSelection) {
			for (const edge of edges)
				if (inSelection(session.graph.state.nodesById.getByUuid(edge.id)?.node_id))
					include(edge.start, edge.end);
			for (const cue of cues)
				if (inSelection(session.graph.state.nodesById.getByUuid(cue.id)?.node_id))
					include(cue.time);
		}
		for (const { node } of rows) {
			if (curveSelection && node.uuid !== curveRow) continue;
			if (node.node_type === 'golden.timeline.triggers') {
				for (const marker of markers(node))
					if (inSelection(session.graph.state.nodesById.getByUuid(marker.id)?.node_id))
						include(marker.time);
			} else if (node.node_type === 'golden.timeline.curve') {
				const curve = param(node, 'curve');
				if (!curve) continue;
				const keys = curveKeys(curve).sort((a, b) => a.time - b.time);
				for (const [index, key] of keys.entries()) {
					if (curveSelection?.segments.includes(key.nodeId))
						include(key.time, keys[index + 1]?.time ?? key.time);
					else if (
						curveSelection ? curveSelection.keys.includes(key.nodeId) : inSelection(key.nodeId)
					)
						include(key.time);
				}
			}
		}
		if (start > end) return;
		const padding =
			start === end ? Math.min(500, duration / 20) : Math.max(1000 / fps, (end - start) / 10);
		return zoomAt({ start: start - padding, end: end + padding }, 0.5, 1, duration, fps);
	}
	function stopShortcutView() {
		if (shortcutMotion.current === 1) return;
		camera = view;
		void shortcutMotion.set(1, { duration: 0 });
	}
	function setShortcutView(next: TimeView | null, focused: HTMLElement) {
		const hadRulerFocus = ruler?.contains(focused);
		const slider = focused.matches('[role="slider"]') ? focused.getAttribute('aria-label') : null;
		const from = view;
		const destination = next ?? { start: 0, end: duration };
		camera = next;
		if (
			prefersReducedMotion.current ||
			(from.start === destination.start && from.end === destination.end)
		) {
			void shortcutMotion.set(1, { duration: 0 });
		} else {
			shortcutFrom = from;
			void shortcutMotion.set(0, { duration: 0 });
			void shortcutMotion.set(1);
		}
		// Recreate the ruler to cancel any in-flight wheel or range animation.
		rulerGeneration++;
		if (hadRulerFocus) {
			void tick().then(() => {
				if (document.activeElement !== document.body) return;
				const control = slider
					? ruler?.querySelector<HTMLElement>(`[role="slider"][aria-label="${slider}"]`)
					: editor;
				control?.focus({ preventScroll: true });
			});
		}
	}
	$effect(() => {
		const unregister = (['view.frame', 'view.home'] as const).map((command) =>
			registerCommandHandler(
				command,
				({ event }) => {
					const focused = document.activeElement;
					if (
						!(focused instanceof HTMLElement) ||
						!editor?.contains(focused) ||
						focused.isContentEditable ||
						focused.closest('input, textarea, select, [role="menu"]') ||
						menuOpen ||
						event?.isComposing
					)
						return false;
					if (!event?.repeat && !scrub.dragging && !rulerPress && !liveEdits.size) {
						if (command === 'view.home') setShortcutView(null, focused);
						else {
							const next = frameSelection(focused);
							if (next) setShortcutView(next, focused);
						}
					}
					return true;
				},
				// Use the enclosing timeline's horizontal camera even when a curve lane has focus.
				{ priority: 250 }
			)
		);
		return () => unregister.forEach((remove) => remove());
	});
	function fileBlockDoubleClick(
		block: UiNodeDto,
		previous: BlockTiming,
		handle: BlockHandle,
		timing: BlockTiming
	) {
		if (isTimelineLocked(block.node_id)) return;
		if (handle === 'move') {
			void chooseReplacementFile(block);
			return;
		}
		if (handle !== 'left' && handle !== 'right') return;
		const sourceDuration = mediaDurations.get(block.uuid);
		const fullLength = boundBlockTiming(
			{ ...timing, length: Infinity },
			sourceDuration,
			fps
		).length;
		if (!clipTrimEdges(timing, fullLength)[handle]) return;
		// Reset to the same legal extent as a trim drag, without snapping to nearby items.
		const frame = 1000 / fps;
		const delta = handle === 'left' ? -timing.offset - frame : fullLength - timing.length + frame;
		const next = dragBlockTiming(timing, handle, delta, fps, [], 0, sourceDuration, duration);
		if (next.length > timing.length + 1e-6) void edit(block, previous, next);
	}
	const timingFields = {
		start: 'start_ms',
		length: 'length_ms',
		offset: 'offset_ms',
		fadeIn: 'fade_in_ms',
		fadeOut: 'fade_out_ms'
	} as const;
	const handleFields: Record<BlockHandle, readonly (keyof BlockTiming)[]> = {
		move: ['start'],
		left: ['start', 'length', 'offset'],
		right: ['length'],
		fadeIn: ['fadeIn'],
		fadeOut: ['fadeOut']
	};
	const liveEdits = new Map<string, ReturnType<typeof openLiveNumericEdit>>();
	$effect(() => {
		// Retire gestures if the layer is locked from another editor panel.
		void lockedLayers.size;
		for (const [uuid, edit] of liveEdits) {
			if (!isTimelineLocked(session.graph.state.nodesById.getByUuid(uuid)?.node_id)) continue;
			liveEdits.delete(uuid);
			edit?.finish(true);
		}
	});
	onDestroy(() => {
		for (const edit of liveEdits.values()) edit?.finish(true);
		liveEdits.clear();
	});
	function editLive(
		key: string,
		label: string,
		owner: UiNodeDto,
		values: Record<string, number>,
		phase: EditPhase,
		write?: Parameters<typeof openLiveNumericEdit>[4]
	) {
		if (isTimelineLocked(owner.node_id)) phase = 'cancel';
		if (phase === 'drag' && !liveEdits.has(key)) {
			const targets = Object.keys(values).map((field) => param(owner, field)?.node_id);
			liveEdits.set(
				key,
				targets.every((id) => id !== undefined)
					? openLiveNumericEdit(
							session,
							label,
							targets,
							(error) => (message = String(error)),
							write
						)
					: null
			);
		}
		const active = liveEdits.get(key);
		if (phase !== 'cancel') active?.update(Object.values(values));
		if (phase !== 'drag') {
			liveEdits.delete(key);
			active?.finish(phase === 'cancel');
		}
	}
	function commitGroup(block: DisplayBlock, handle: BlockHandle, next: BlockTiming) {
		try {
			const edits = groupTiming(block, handle, next, fps).flatMap(({ node, timing, original }) =>
				(Object.keys(timingFields) as (keyof BlockTiming)[])
					.filter((key) => Math.abs(timing[key] - original[key]) > 1e-6)
					.map((key) =>
						set(timingNode(node), timingFields[key], { kind: 'float', value: timing[key] })
					)
			);
			void editTogether('Edit grouped clips', edits);
		} catch (error) {
			message = String(error);
		}
	}
	function editBlockGesture(
		block: UiNodeDto,
		handle: BlockHandle,
		next: BlockTiming,
		phase: EditPhase
	) {
		const owner = timingNode(block);
		const values = Object.fromEntries(
			handleFields[handle].map((key) => [timingFields[key], next[key]])
		);
		// A file's left trim must present the new offset and length to source validation together.
		const atomic: Parameters<typeof editLive>[5] =
			isFileBlock(block.node_type) && handle === 'left'
				? (edits, applied) => {
						const value = (key: keyof BlockTiming) =>
							edits.find(({ node }) => session.getNodeData(node)?.decl_id === timingFields[key])
								?.value.value ?? null;
						return invokeMediaEdit(
							session,
							{
								kind: 'SetSequenceBlockTiming',
								block: block.uuid,
								start_ms: value('start'),
								length_ms: value('length'),
								offset_ms: value('offset'),
								fade_in_ms: null,
								fade_out_ms: null
							},
							applied
						);
					}
				: undefined;
		editLive(block.uuid, 'Edit sequence block', owner, values, phase, atomic);
	}
	async function edit(block: UiNodeDto, previous: BlockTiming, next: BlockTiming) {
		const changed = (key: keyof BlockTiming) => Math.abs(previous[key] - next[key]) > 1e-8;
		const value = (key: keyof BlockTiming) => (changed(key) ? next[key] : null);
		const intents = (Object.keys(timingFields) as (keyof BlockTiming)[])
			.filter(changed)
			.map((key) => set(timingNode(block), timingFields[key], { kind: 'float', value: next[key] }));
		return editTogether(
			'Edit sequence block',
			intents,
			isFileBlock(block.node_type)
				? (applied) =>
						invokeMediaEdit(
							session,
							{
								kind: 'SetSequenceBlockTiming',
								block: block.uuid,
								start_ms: value('start'),
								length_ms: value('length'),
								offset_ms: value('offset'),
								fade_in_ms: value('fadeIn'),
								fade_out_ms: value('fadeOut')
							},
							applied
						)
				: undefined
		);
	}
	async function editTogether(
		label: string,
		intents: ParameterEdit[],
		commit?: (applied?: Parameters<WorkbenchSession['sendIntents']>[1]) => Promise<unknown>
	) {
		if (!intents.length) return;
		const generation = session.snapshotGeneration;
		const owners = intents.map(({ node }) => session.getNodeData(node)?.uuid);
		const current = () =>
			session.snapshotGeneration === generation &&
			intents.every(
				({ node }, index) =>
					session.getNodeData(node)?.uuid === owners[index] && !isTimelineLocked(node)
			);

		async function apply(applied?: Parameters<WorkbenchSession['sendIntents']>[1]) {
			if (commit) {
				await commit(applied);
				return;
			}
			const id = intents.length > 1 ? crypto.randomUUID() : null;
			if (id) await session.sendIntent({ kind: 'beginEdit', client_edit_id: id, label });
			try {
				await session.sendIntents(intents, applied);
			} finally {
				if (id) await session.sendIntent({ kind: 'endEdit', client_edit_id: id }, applied);
			}
		}

		const operation = session.editOperations.open({
			current,
			build: (scope) => ({
				async finish() {
					await scope.ready;
					if (scope.current) await apply(scope.applied);
				},
				async cancel() {}
			})
		});
		try {
			if (operation) {
				operation.publish(intents);
				await operation.confirm();
			} else {
				await session.editOperations.pendingBarrier;
				if (current()) await apply();
			}
			message = '';
		} catch (error) {
			message = String(error);
		}
	}
	function markers(node: UiNodeDto) {
		return children(node)
			.filter((n) => n.node_type === 'golden.timeline.trigger')
			.map((n) => ({
				id: n.uuid,
				time: scalar(n, 'time_ms'),
				flagY: scalar(n, 'flag_y'),
				renameable: n.meta.user_permissions.can_edit_name,
				label: n.meta.label
			}));
	}
	function markerMove(id: string, time: number, flagY?: number, rippleMove = false) {
		const node = session.graph.state.nodesById.getByUuid(id);
		if (!node) return;
		const intents: ParameterEdit[] = [];
		if (time !== scalar(node, 'time_ms'))
			intents.push(set(node, 'time_ms', { kind: 'float', value: time }));
		if (flagY !== undefined && flagY !== scalar(node, 'flag_y'))
			intents.push(set(node, 'flag_y', { kind: 'float', value: flagY }));
		void editTogether(
			'Move ' + node.meta.label,
			intents,
			rippleMove
				? (applied) =>
						invokeMediaEdit(
							session,
							{ kind: 'MoveSequenceCue', cue: id, time_ms: time, ripple: true },
							applied
						)
				: undefined
		);
	}
	function markerGesture(
		id: string,
		phase: EditPhase,
		time: number,
		flagY?: number,
		rippleMove = false
	) {
		const node = session.graph.state.nodesById.getByUuid(id);
		if (!node) {
			liveEdits.delete(id);
			return;
		}
		const values: Record<string, number> = { time_ms: time };
		if (flagY !== undefined) values.flag_y = flagY;
		editLive(
			id,
			'Move ' + node.meta.label,
			node,
			values,
			phase,
			rippleMove
				? ([edit], applied) =>
						invokeMediaEdit(
							session,
							{ kind: 'MoveSequenceCue', cue: id, time_ms: edit.value.value, ripple: true },
							applied
						)
				: undefined
		);
	}
	function rename(id: string, label: string) {
		const node = session.graph.state.nodesById.getByUuid(id);
		if (node?.meta.user_permissions.can_edit_name && !isTimelineLocked(node.node_id))
			void sendPatchMetaIntent(node.node_id, { label });
	}
	function markerSelect(id: string) {
		const n = session.graph.state.nodesById.getByUuid(id);
		if (n) select(n);
	}
	function markerRemove(id: string) {
		const n = session.graph.state.nodesById.getByUuid(id);
		if (n && !isTimelineLocked(n.node_id)) void requestRemoveNodesById([n.node_id]);
	}
	function snapMarker(time: number, id: string) {
		return magnet && width
			? snapTime(time, targets(id), ((view.end - view.start) * 7) / width)
			: time;
	}
	const toggle = (list: string[], id: string) =>
		list.includes(id) ? list.filter((value) => value !== id) : [...list, id];
</script>

<svelte:window onpointerdown={clearOnBackground} bind:devicePixelRatio={pixelRatio} />

<!-- The timeline editing surface receives keyboard focus independently of its controls. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="editor"
	role="group"
	aria-label="Sequence timeline"
	aria-keyshortcuts="Space F H"
	tabindex="0"
	onpointerdowncapture={stopShortcutView}
	onkeydown={transportKey}
	bind:this={editor}
	style:--playhead-width={pixelAlignedWidth(pixelRatio)}>
	<div
		class="header"
		role="presentation"
		onpointerdowncapture={readScrubModifier}
		onpointermovecapture={readScrubModifier}
		onpointerupcapture={readScrubModifier}
		onkeydowncapture={() => (shiftScrub = false)}>
		<div class="corner">
			<TimelineTransport
				{position}
				{duration}
				{fps}
				{playing}
				looping={flag('looping')}
				{magnet}
				{magnetIcon}
				{ripple}
				onripple={cueTiming ? (value) => (ripple = value) : undefined}
				onseek={seekFromHeader}
				ondurationedit={editDuration}
				onaction={action} />
			<div class="add">
				<div role="group" aria-label="Add layer">
					<NodeAddButton
						node={layerParent}
						items={choices}
						disabled={isTimelineLocked(layerParent.node_id)}
						onCreateItem={(i) => addLayer(i.node_type)} />
				</div>
			</div>
		</div>
		<div
			bind:clientWidth={width}
			bind:this={ruler}
			role="presentation"
			data-local-context-menu
			onpointerdowncapture={startRulerMenu}
			onpointermovecapture={moveRulerMenu}
			onpointerupcapture={finishRulerMenu}
			onpointercancelcapture={cancelRulerMenu}
			onlostpointercapture={cancelRulerMenu}
			onwheelcapture={stopShortcutView}
			oncontextmenu={(event) => {
				const target = (event.target as Element).closest<HTMLElement>(
					'[aria-label="Sequence playhead"]'
				);
				if (!target) return;
				event.preventDefault();
				if (event.button !== 2 && !rulerPress) {
					const rect = target.getBoundingClientRect();
					showRulerMenu(target, rect.left, rect.bottom, position);
				}
			}}>
			{#key rulerGeneration}
				<TimelineRuler
					{view}
					{duration}
					{position}
					{fps}
					{cues}
					ripple={cueTiming ? ripple : undefined}
					onview={(next) => {
						stopShortcutView();
						camera = next;
					}}
					onseek={seekFromHeader}
					oncue={markerSelect}
					oncreatecue={(time) => create(cueManager, 'golden.timeline.cue', 'time_ms', time)}
					onmovecue={markerMove}
					onmovecuegesture={markerGesture}
					onrenamecue={rename}
					onremovecue={markerRemove}
					snap={snapMarker} />
			{/key}
		</div>
	</div>
	{#if presentation.controls.length}
		<ClipLayoutBar
			{session}
			controls={presentation.controls}
			conflicts={presentation.conflicts}
			{detail}
			toggle={() => (detail = !detail)}
			selection={selectedClips.length}
			enabled={selectedClips[0]?.meta.enabled ?? false}
			ontoggle={() => void toggleCombined(selectedClips)} />
	{/if}
	{@render drawRows(sequence.node_id, 0, false)}
	<ContextMenu
		bind:open={menuOpen}
		anchor={menu?.anchor}
		items={menu?.items ?? []}
		insideElements={[menu?.trigger ?? null]}
		minWidthRem={10} />
	{#if message}<p role="alert">{message}</p>{/if}
</div>

{#snippet compactMarkers(items: { id: string; time: number }[], type: 'trigger' | 'key')}
	{#each items as item (item.id)}
		{#if item.time >= view.start && item.time <= view.end}
			<span
				class="compact-marker"
				data-compact-marker={type}
				style:left={((item.time - view.start) / (view.end - view.start)) * 100 + '%'}
				aria-hidden="true">
			</span>
		{/if}
	{/each}
{/snippet}

{#snippet drawRows(parent: number, depth: number, parentLocked: boolean)}
	{#each rowsByParent.get(parent) ?? [] as row (row.node.uuid)}
		{@const mini = minimized.includes(row.node.uuid)}
		{@const locked = parentLocked || lockedLayers.has(row.node.uuid)}
		{@const closed = folded.includes(row.node.uuid) || mini}
		{@const inset = Math.min(depth * 10, 38) + 2 + 'px'}
		<div
			class:layer-group={row.group}
			style:--row-inset={inset}
			style:--row-end-inset={Math.min(depth, 4) * 6 + 3 + 'px'}>
			{#if row.group}
				<div
					class="group-panel"
					style:--group-color={getContainerColorForNode(row.node)}
					aria-hidden="true">
				</div>
			{/if}
			{#snippet contents()}
				{@const spans = row.slots ? [] : overlaps(row)}
				{#each row.blocks as block (block.node.uuid)}
					{@const mediaKind = mediaKinds.get(block.node.uuid)}
					{@const audio = block.node.node_type === audioBlock}
					<div
						class="clip-item"
						data-clip-count={block.members?.length}
						class:stacked={!mini && !!row.slots}
						style:--slot-top={row.slots ? (100 * (block.slot ?? 0)) / row.slots + '%' : undefined}
						style:--slot-height={row.slots ? 100 / row.slots + '%' : undefined}
						data-timeline-clip={block.node.node_type === clipBlock ? block.node.uuid : undefined}
						data-preset-block={isPresetBlock(block.node.node_type) ? block.node.uuid : undefined}
						class:disabled-clip={block.node.node_type === clipBlock && !block.node.meta.enabled}
						data-sequence-block={isFileBlock(block.node.node_type) || block.node.node_type === clipBlock
							? block.node.uuid
							: undefined}
						data-audio-block={audio ? block.node.uuid : undefined}>
						<TimelineBlock
							timing={block.timing}
							sourceDuration={mediaDurations.get(block.node.uuid)}
							timelineDuration={duration}
							{view}
							label={blockLabel(block)}
							labelIcon={audio
								? audioIcon
								: isPresetBlock(block.node.node_type)
									? presetIcon
									: mediaKind
										? mediaIcons[mediaKind]
										: undefined}
							{width}
							{magnet}
							{fps}
							targets={targets(block.node.uuid)}
							selected={(block.members ?? [block]).some((b) => spatialClips.has(b.node.node_id)) ||
								(block.members
									? selectedGroup(block.members.map((m) => m.node))
									: selectedId === block.node.node_id)}
							onselect={() =>
								block.members
									? session.selectNodes(
											block.members.map((m) => m.node.node_id),
											'REPLACE'
										)
									: select(block.node)}
							onrename={!block.members && block.node.meta.user_permissions.can_edit_name
								? (label) => rename(block.node.uuid, label)
								: undefined}
							ondoubleclick={block.members
								? () => (detail = true)
								: isFileBlock(block.node.node_type)
									? (handle, timing) =>
											fileBlockDoubleClick(block.node, block.timing, handle, timing)
									: undefined}
							onpreview={(timing) =>
								timing ? editingClips.add(block.node.uuid) : editingClips.delete(block.node.uuid)}
							oneditgesture={(handle, next, phase) => {
								if (block.members) {
									if (phase === 'commit') commitGroup(block, handle, next);
								} else if (layout && !detail && block.node.node_type === clipBlock) {
									// Keep the dragged block mounted until pointer-up even if it changes buckets.
									if (phase === 'commit') void edit(block.node, block.timing, next);
								} else editBlockGesture(block.node, handle, next, phase);
							}}>
							{#snippet filmstrip(timing)}
								{#if isFileBlock(block.node.node_type)}
									{@const fullLength = boundBlockTiming(
										{ ...timing, length: Infinity },
										mediaDurations.get(block.node.uuid),
										fps
									).length}
									{@const trimmed = clipTrimEdges(timing, fullLength)}
									<SequenceFilmstrip
										block={block.node.uuid}
										{timing}
										{view}
										{width}
										{session}
										{playing}
										{audio}
										cache={filmstrips}
										editing={editingClips.has(block.node.uuid)}
										onmetadata={(duration, kind) => {
											if (duration == null) mediaDurations.delete(block.node.uuid);
											else mediaDurations.set(block.node.uuid, duration);
											if (kind == null) mediaKinds.delete(block.node.uuid);
											else mediaKinds.set(block.node.uuid, kind);
										}} />
									{#if trimmed.left}<span class="trim-edge left" aria-hidden="true"></span>{/if}
									{#if trimmed.right}<span class="trim-edge right" aria-hidden="true"></span>{/if}
								{/if}
								{#if audio}
									<SequenceWaveform
										{session}
										block={block.node.uuid}
										file={audioFile(block.node)}
										{timing}
										{view}
										{width} />
								{/if}
							{/snippet}
						</TimelineBlock>
					</div>
				{/each}
				{#each spans as span (span.start)}
					<div
						class="clip-overlap"
						aria-hidden="true"
						style:left={(100 * (span.start - view.start)) / (view.end - view.start) + '%'}
						style:width={(100 * (span.end - span.start)) / (view.end - view.start) + '%'}>
					</div>
				{/each}
				<div
					class="playhead"
					style:left={pixelAlignedOffset(
						(position - view.start) / (view.end - view.start),
						width,
						pixelRatio
					)}>
				</div>
			{/snippet}
			<SequenceLayerRow
				node={row.node}
				combined={!!row.sources}
				slots={row.slots}
				title={row.title}
				ontoggle={() => void toggleCombined(row.sources ?? [])}
				{mini}
				{locked}
				{parentLocked}
				selected={row.sources ? selectedGroup(row.sources) : selectedId === row.node.node_id}
				dropZone={rowDrop?.uuid === row.node.uuid && rowDrop.zone !== 'after-group'
					? rowDrop.zone
					: undefined}
				onmini={() => (minimized = toggle(minimized, row.node.uuid))}
				onlock={() => (row.sources ?? [row.node]).forEach(toggleLayerLock)}
				ondragstart={(event) => startRowDrag(event, row.node)}
				ondragend={clearRowDrag}
				ondragover={(event) => rowDragOver(event, row)}
				ondragleave={(event) => leaveRow(event, row.node.uuid)}
				ondrop={(event) => dropRow(event, row)}
				group={row.group}
				folded={folded.includes(row.node.uuid)}
				onfold={() => {
					if (mini) {
						minimized = toggle(minimized, row.node.uuid);
						folded = folded.filter((id) => id !== row.node.uuid);
					} else folded = toggle(folded, row.node.uuid);
				}}
				onselect={() =>
					row.sources
						? session.selectNodes(
								row.sources.map((n) => n.node_id),
								'REPLACE'
							)
						: select(row.node)}
				onadd={(type) =>
					create(
						row.node,
						type,
						isPresetBlock(type) || type === clipBlock
							? 'timing/start_ms'
							: type === genericBlock
								? 'start_ms'
								: undefined
					)}>
				{#if isFileLayer(row.node.node_type)}
					<SourceDropZone
						addLabel={row.node.node_type === audioLayer ? 'Add audio block' : 'Add media block'}
						disabled={locked}
						data-local-context-menu
						oncontextmenu={(event) => showBlockLayerMenu(row.node, event)}
						ondblclick={(event) => chooseBlockFile(row.node, event)}
						assetDestination={(area, event) => assetDestination(row.node, area, event)}
						acceptShader={row.node.node_type === mediaLayer}
						onsource={row.node.node_type === mediaLayer
							? (source, _, event) => void dropSource(row.node, source, event)
							: undefined}>
						{@render contents()}
					</SourceDropZone>
				{:else if isPresetLayer(row.node.node_type) || row.node.node_type === clipLayer}
					<div
						class="block-track"
						data-clip-layer={row.node.node_type === clipLayer ? row.node.uuid : undefined}
						data-local-context-menu={row.node.node_type === clipLayer ? '' : undefined}
						role="presentation"
						oncontextmenu={row.node.node_type === clipLayer
							? (event) => showBlockLayerMenu(row.node, event)
							: undefined}
						ondragover={(event) => dropPreset(row.node, event)}
						ondrop={(event) => dropPreset(row.node, event)}
						ondblclick={(event) => {
							if (row.sources && !(event.target as Element).closest('.block')) detail = true;
							else addBlockAt(row.node, event);
						}}>
						{@render contents()}
					</div>
				{:else if row.node.node_type === 'golden.timeline.curve'}
					{@const curve = param(row.node, 'curve')}
					{#if curve}
						{#if mini}
							{@render compactMarkers(curveKeys(curve), 'key')}
						{:else}
							{#key locked}
								<AnimationCurveNodeEditor
									curveNode={curve}
									onselectioninput={(next) => curveSelections.set(row.node.uuid, next)}
									onselectionclear={() =>
										curveSelections.set(row.node.uuid, { keys: [], segments: [] })}
									positionStep={1 / fps}
									horizontalView={{ start: view.start / 1000, end: view.end / 1000 }}
									fill
									showNumbers={false}
									showBounds={false} />
							{/key}
						{/if}
					{/if}
					{@render contents()}
				{:else if row.node.node_type === 'golden.timeline.triggers'}
					{#if mini}
						{@render compactMarkers(markers(row.node), 'trigger')}
					{:else}
						<MarkerLane
							label="Trigger lane"
							flags
							selected={selectedId != null ? session.getNodeData(selectedId)?.uuid : undefined}
							markers={markers(row.node)}
							{view}
							{position}
							{fps}
							oncreate={(time, flagY) =>
								create(row.node, 'golden.timeline.trigger', 'time_ms', time, flagY)}
							onselect={markerSelect}
							onmove={markerMove}
							onmovegesture={markerGesture}
							onrename={rename}
							onremove={markerRemove}
							snap={snapMarker} />
					{/if}
					{@render contents()}
				{:else}
					{@render contents()}
				{/if}
			</SequenceLayerRow>
			{#if !mini && (isFileLayer(row.node.node_type) || row.node.node_type === clipLayer)}
				{#each row.blocks.flatMap((b) => b.members ?? [b]) as block (block.node.uuid)}
					{#each animationLanes(block.node) as lane (lane.uuid)}
						{#if animationShown(block.node, lane.uuid)}
							<SequenceAnimationLane
								{session}
								{lane}
								block={block.node}
								timing={block.timing}
								{view}
								{width}
								{position}
								{fps}
								{locked}
								height={animationHeights.get(lane.uuid)}
								onresize={(height) => animationHeights.set(lane.uuid, height)}
								onclose={() => hideAnimation(block.node.uuid, lane.uuid)}
								oninsert={(position) =>
									void authorMedia({
										kind: 'InsertSequenceAnimationKey',
										block: block.node.uuid,
										lane: lane.uuid,
										position
									})} />
						{/if}
					{/each}
				{/each}
			{/if}
			{#if row.group}
				<div class="group-children" class:closed inert={closed}>
					<div class="group-rows">
						{@render drawRows(row.node.node_id, depth + 1, locked)}
					</div>
				</div>
			{/if}
		</div>
		{#if row.group && !closed && rowsByParent.has(row.node.node_id)}
			<div
				class="group-end"
				class:available={dragged && rowDropOwner(dragged, row, 'after-group')}
				class:active={rowDrop?.uuid === row.node.uuid && rowDrop.zone === 'after-group'}
				style:--row-inset={inset}
				role="presentation"
				data-sequence-group-end
				ondragover={(event) => rowDragOver(event, row, 'after-group')}
				ondragleave={(event) => leaveRow(event, row.node.uuid, true)}
				ondrop={(event) => dropRow(event, row, 'after-group')}>
			</div>
		{/if}
	{/each}
{/snippet}

<style>
	.block-track {
		position: absolute;
		inset: 0;
	}
	.trim-edge {
		position: absolute;
		inset-block: 0;
		width: 4px;
		z-index: 1;
		background: repeating-linear-gradient(135deg, #ffe2a6 0 2px, #48331b 2px 4px);
		pointer-events: none;
	}
	.trim-edge.left {
		left: 0;
	}
	.trim-edge.right {
		right: 0;
	}
	.editor {
		width: 100%;
		height: 100%;
		overflow: auto;
		--label-width: clamp(190px, 25%, 240px);
		--timeline-divider: #a9b5c21c;
		--timeline-soft-shadow: 0 2px 6px #0005, 0 1px 2px #0003;
		font-size: 12px;
	}
	.header {
		display: grid;
		grid-template-columns: var(--label-width) minmax(0, 1fr);
		border-bottom: 1px solid var(--timeline-divider);
	}
	.corner {
		position: relative;
		z-index: 5;
		min-width: 0;
		margin: 0 3px 3px 0;
		padding: 4px 7px;
		border-radius: 7px;
		background: #aaa1;
		box-shadow: var(--timeline-soft-shadow);
	}
	.add {
		position: absolute;
		right: 2px;
		/* Align with Total time so the actions cannot cover the transport's Magnet. */
		bottom: 30px;
		display: flex;
		align-items: center;
		gap: 3px;
	}
	.clip-item {
		display: contents;
	}
	.clip-item.stacked {
		display: block;
		position: absolute;
		inset-inline: 0;
		top: var(--slot-top);
		height: var(--slot-height);
		pointer-events: none;
	}
	.stacked :global(.block) {
		pointer-events: auto;
	}
	.disabled-clip :global(.block) {
		opacity: 0.45;
	}
	.compact-marker {
		position: absolute;
		background: var(--gc-color-selection, #8dd7ec);
		pointer-events: none;
	}
	.compact-marker[data-compact-marker='trigger'] {
		inset-block: 4px;
		width: 2px;
		transform: translateX(-50%);
	}
	.compact-marker[data-compact-marker='key'] {
		top: 50%;
		width: 7px;
		height: 7px;
		transform: translate(-50%, -50%) rotate(45deg);
	}
	.clip-item[data-audio-block] :global([data-block-label]) {
		position: absolute;
		top: 2px;
		left: 10px;
		max-width: calc(100% - 20px);
	}
	/* The shared timeline controls keep their behavior, with a MapGyver-specific finish. */
	.header :global(.ruler) {
		grid-template-rows: minmax(18px, 1fr) minmax(23px, 1.15fr) minmax(27px, 1.25fr);
	}
	.header :global(.scale) {
		border-block-color: var(--timeline-divider);
	}
	.header :global([aria-label='Cue bar'] .marker) {
		--marker-accent: var(--cue-color, var(--accent-color, #e4ab59));
		--marker-panel: var(--panel-bg, var(--gc-color-panel, #292a30));
		top: 2px;
		max-height: calc(100% - 5px);
		padding-block: 0;
		border-radius: 6px;
		border-inline-width: 2px 0;
		border-color: color-mix(in srgb, var(--marker-accent) 65%, var(--marker-panel));
		background: color-mix(in srgb, var(--marker-accent) 20%, var(--marker-panel));
		box-shadow: var(--timeline-soft-shadow);
	}
	.header :global([aria-label='Cue bar'] .marker.trailing) {
		border-inline-width: 0 2px;
	}
	.header :global([aria-label='Cue bar'] .marker:is(:hover, :focus-visible, .chosen)) {
		z-index: 1;
		background: color-mix(in srgb, var(--marker-accent) 32%, var(--marker-panel));
	}
	.header :global([aria-label='Cue bar']:has(.jump-link) .marker) {
		max-height: calc(100% - 11px);
	}
	.header :global([aria-label='Cue bar'] .jump-link) {
		bottom: 4px;
		height: 2px;
		border-radius: 2px;
		color: #83cbbf;
		background: currentColor;
		filter: drop-shadow(0 1px 2px #0006);
	}
	.header :global([aria-label='Cue bar'] .jump-link::before) {
		width: 2px;
		height: 5px;
		border-radius: 2px;
	}
	.header :global([aria-label='Cue bar'] .jump-link::after) {
		top: 50%;
		right: 1px;
		width: 6px;
		height: 6px;
		box-sizing: border-box;
		border-width: 2px;
		border-color: currentColor;
		border-radius: 0 1px 0 0;
		transform: translateY(-50%) rotate(45deg);
	}
	.header :global([aria-label='Cue bar'] .jump-link.backward::after) {
		right: auto;
		left: 1px;
		transform: translateY(-50%) rotate(-135deg);
	}
	.editor :global(.track .block) {
		border-color: #9ab8c04d;
		border-radius: 7px;
		box-shadow: var(--timeline-soft-shadow);
	}
	.editor :global(.track .flag-label) {
		border-block-color: #ffffff19;
		box-shadow: var(--timeline-soft-shadow);
	}
	.layer-group {
		position: relative;
	}
	.group-children {
		display: grid;
		grid-template-rows: 1fr;
		transition: grid-template-rows 160ms ease;
	}
	.group-children.closed {
		grid-template-rows: 0fr;
	}
	.group-rows {
		position: relative;
		min-height: 0;
		overflow: hidden;
		--group-bottom-inset: 2px;
	}
	.group-panel {
		position: absolute;
		inset: 1px auto var(--group-bottom-inset, 1px) var(--row-inset);
		width: calc(var(--label-width) - var(--row-inset) - var(--row-end-inset));
		box-sizing: border-box;
		border-inline-start: 2px solid color-mix(in srgb, var(--group-color) 70%, transparent);
		border-radius: 8px;
		background: linear-gradient(
			to bottom,
			color-mix(in srgb, var(--group-color) 25%, transparent) 0 25px,
			color-mix(in srgb, var(--group-color) 7%, transparent) 29px
		);
		box-shadow: var(--timeline-soft-shadow);
		pointer-events: none;
	}
	.group-end {
		position: relative;
		height: 10px;
	}
	.group-end.available::after {
		content: '';
		position: absolute;
		inset: 4px 3px auto var(--row-inset);
		height: 2px;
		border-radius: 2px;
		background: var(--timeline-divider);
		pointer-events: none;
	}
	.group-end.active::after {
		background: #72c6e4;
	}
	@media (prefers-reduced-motion: reduce) {
		.group-children {
			transition-duration: 0s;
		}
	}
	.playhead {
		position: absolute;
		z-index: 4;
		top: 0;
		bottom: 0;
		width: var(--playhead-width);
		background: var(--accent-color, #e4ab59);
		pointer-events: none;
	}
	.clip-overlap {
		position: absolute;
		z-index: 2;
		inset-block: 4px;
		box-sizing: border-box;
		border-inline: 1px solid rgb(255 227 177 / 55%);
		background: repeating-linear-gradient(
			135deg,
			rgb(255 227 177 / 20%) 0 2px,
			rgb(16 19 23 / 18%) 2px 7px
		);
		pointer-events: none;
	}
	.editor p {
		color: var(--error-color, #f99);
	}
</style>
