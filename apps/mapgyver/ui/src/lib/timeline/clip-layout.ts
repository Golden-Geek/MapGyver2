import { authoredRows } from '../media/authored-rows.ts';
import type { UiNodeDto as Node } from 'golden_ui';
import type { BlockTiming, BlockHandle } from 'golden_timeline_ui';
import { clipLayer } from './block-layers.ts';

type Path = string[];
type LayerMode = {
	value: string;
	by: 'source' | 'all' | 'partition' | 'target' | 'lookup';
	label?: string;
	separate?: string;
};
type BlockMode = { value: string; by: 'source' | 'all' | 'cues' | 'markers' };
export type ClipLayout = {
	settings: string;
	tracks: string;
	layout: {
		layers: Path;
		blocks: Path;
		layerModes: LayerMode[];
		blockModes: BlockMode[];
		target?: Path;
		marker?: Path;
		lookup?: { collection: Path; key: Path; group: Path };
	};
};
type Action = { node: Node; timing: BlockTiming };
export type DisplayBlock = Action & { members?: Action[]; title?: string; slot?: number };
export type Row = {
	node: Node;
	parent: number;
	group: boolean;
	blocks: DisplayBlock[];
	sources?: Node[];
	slots?: number;
	title?: string;
};
type Children = (node: Node) => Node[];
type Access = {
	children: Children;
	find: (uuid: string) => Node | undefined | null;
	locked: (id: number) => boolean;
};
type Cue = { id: string; time: number; label: string };

function path(root: Node | undefined | null, fields: Path, children: Children) {
	let node = root;
	for (const id of fields) {
		if (!node) return;
		node = children(node).find((n) => n.decl_id === id);
	}
	return node;
}
function value(field: Node | undefined | null) {
	const data = field?.data;
	if (data?.kind !== 'parameter') return;
	const v = data.param.value;
	if (v.kind === 'str' || v.kind === 'enum' || v.kind === 'bool') return v.value;
}
function envelope(actions: Action[]): BlockTiming {
	const start = Math.min(...actions.map((a) => a.timing.start));
	const end = Math.max(...actions.map((a) => a.timing.start + a.timing.length));
	const edge = (first: boolean) => {
		const fades = actions
			.filter(({ timing: t }) =>
				first ? t.start === start : Math.abs(t.start + t.length - end) < 1e-5
			)
			.map(({ timing: t }) => (first ? t.fadeIn : t.fadeOut));
		return fades.every((v) => v === fades[0]) ? fades[0] : 0;
	};
	return { start, length: end - start, offset: 0, fadeIn: edge(true), fadeOut: edge(false) };
}

// Fold a single group of sibling layers. The first node is only a stable
// display key. Selection and every edit address the original members.
function groupBlocks(
	actions: Action[],
	mode: BlockMode,
	anchors: Cue[],
	children: Children,
	warn: (message: string) => void
): DisplayBlock[] {
	if (mode.by === 'source') return actions;
	const buckets = Map.groupBy(actions, ({ timing: t, node }) => {
		if (mode.by === 'all') return -1;
		const index = anchors.findLastIndex((c) => c.time <= t.start + 1e-5);
		const end = anchors[index + 1]?.time;
		if (end != null && t.start + t.length > end + 1e-5) {
			warn(node.meta.label + ' crosses a boundary. Its timing was kept intact.');
			return node.uuid;
		}
		return index;
	});
	const blocks: DisplayBlock[] = [];
	for (const [key, members] of buckets) {
		if (members.length === 1) {
			blocks.push(members[0]);
			continue;
		}
		const states = new Set(members.map(({ node }) => node.meta.enabled));
		const linked = new Set(members.map(({ node }) => value(path(node, ['follow_cues'], children))));
		if (states.size > 1 || linked.size > 1) {
			warn(
				states.size > 1
					? 'Enabled and disabled clips are shown separately.'
					: 'Detached and cue-linked clips are shown separately.'
			);
			blocks.push(...members);
			continue;
		}
		const label = typeof key === 'number' && key >= 0 ? anchors[key]?.label : undefined;
		blocks.push({
			node: members[0].node,
			timing: envelope(members),
			members,
			title: (label || mode.value) + ' · ' + members.length + ' clips'
		});
	}
	return blocks.sort((a, b) => a.timing.start - b.timing.start);
}

// A combined layer may contain several full-length actions. Give simultaneous
// blocks separate hit areas, recycling a slot as soon as its action ends.
function stack(row: Row): Row {
	if (row.node.node_type !== clipLayer || row.blocks.length < 2) return row;
	const ends: number[] = [];
	const blocks = [...row.blocks]
		.sort((a, b) => a.timing.start - b.timing.start)
		.map((block) => {
			const next = ends.findIndex((t) => t <= block.timing.start + 1e-5);
			const slot = next < 0 ? ends.length : next;
			ends[slot] = block.timing.start + block.timing.length;
			return { ...block, slot };
		});
	return ends.length > 1 ? { ...row, blocks, slots: ends.length } : row;
}

export function clipRows(
	original: readonly Row[],
	cues: readonly Cue[],
	binding: ClipLayout | null,
	detail: boolean,
	access: Access
) {
	const controls: Node[] = [];
	const conflicts = new Set<string>();
	const source = { rows: original, controls, conflicts };
	if (!binding) return source;
	const { children, find, locked } = access;
	const { layout, tracks } = binding;
	const settings = find(binding.settings);
	const layerField = path(settings, layout.layers, children);
	const blockField = path(settings, layout.blocks, children);
	if (!layerField || !blockField) return source;
	controls.push(layerField, blockField);
	const layers = layout.layerModes.find((m) => m.value === value(layerField));
	const blocks = layout.blockModes.find((m) => m.value === value(blockField));
	if (detail) return { ...source, rows: original.map(stack) };
	if (!layers || !blocks) return source;
	const anchors = cues
		.filter(
			(c) =>
				blocks.by !== 'markers' ||
				value(path(find(c.id), ['extension_settings', ...layout.marker!], children)) === true
		)
		.sort((a, b) => a.time - b.time);
	const lookup = new Map<string, string | null>();
	if (layers.by === 'lookup' && layout.lookup) {
		const collection = path(settings, layout.lookup.collection, children);
		if (collection)
			for (const { node: obj } of authoredRows(collection, children)) {
				const key = value(path(obj, layout.lookup.key, children));
				const group = value(path(obj, layout.lookup.group, children));
				if (typeof key === 'string' && typeof group === 'string')
					lookup.set(key, lookup.has(key) ? null : group.trim());
			}
	}
	function group(row: Row, mode: LayerMode) {
		if (mode.by === 'source' || !row.blocks.length) return;
		if (mode.by === 'all') return mode.label;
		const keys = new Set<string>();
		for (const { node } of row.blocks) {
			const collection = path(node, ['extension_settings', tracks], children);
			if (!collection || !children(collection).length) return;
			for (const track of children(collection)) {
				const key = value(path(track, layout.target!, children));
				if (typeof key !== 'string' || !key.trim()) return;
				keys.add(key);
			}
		}
		const [key] = keys;
		if (keys.size !== 1) {
			conflicts.add(row.node.meta.label + ' contains multiple targets. Its layer was kept intact.');
			return;
		}
		if (mode.by === 'partition') return key === mode.separate ? undefined : mode.label;
		if (mode.by === 'target') return key;
		const label = lookup.get(key);
		if (label === null)
			conflicts.add('Ambiguous grouping key “' + key + '”. Give each row a unique key.');
		return label || undefined;
	}

	const groups = new Map<string, Row[]>();
	for (const row of original) {
		if (row.node.node_type !== clipLayer) continue;
		const label = group(row, layers);
		const id = JSON.stringify([row.parent, label ?? null, label ? null : row.node.uuid]);
		const list = groups.get(id) ?? [];
		list.push(row);
		groups.set(id, list);
	}
	const merged = new Map<Row, Row | null>();
	for (const siblings of groups.values()) {
		const [first] = siblings;
		const mixed = siblings.some(
			(row) =>
				row.node.meta.enabled !== first.node.meta.enabled ||
				locked(row.node.node_id) !== locked(first.node.node_id)
		);
		if (mixed) conflicts.add('Layers with different enable or lock states are shown separately.');
		for (const rows of mixed ? siblings.map((row) => [row]) : [siblings]) {
			const [head] = rows;
			const combined = rows.length > 1;
			const items = rows.flatMap((row) => row.blocks);
			const folded = groupBlocks(items, blocks, anchors, children, (msg) => conflicts.add(msg));
			merged.set(head, {
				...head,
				blocks: folded,
				...(combined ? { title: group(head, layers), sources: rows.map((r) => r.node) } : {})
			});
			for (const other of rows.slice(1)) merged.set(other, null);
		}
	}
	return {
		rows: original.flatMap((row) => (merged.has(row) ? (merged.get(row) ?? []) : row)).map(stack),
		controls,
		conflicts
	};
}

// Use the same rounded coordinate for every shared edge. Reject the entire
// gesture if an action would lose its last frame.
export function groupTiming(
	block: DisplayBlock,
	handle: BlockHandle,
	next: BlockTiming,
	fps: number
) {
	const { timing: old, members } = block;
	if (!members || !(old.length > 0 && next.length > 0 && fps > 0))
		throw Error('Invalid clip group');
	const snap = (ms: number) => (Math.round((ms * fps) / 1000) * 1000) / fps;
	const scale = next.length / old.length;
	const map = (ms: number) => snap(next.start + (ms - old.start) * scale);
	return members.map(({ node, timing: t }) => {
		const timing = { ...t };
		if (handle === 'fadeIn' || handle === 'fadeOut') {
			const outer =
				handle === 'fadeIn' ? t.start - old.start : t.start + t.length - old.start - old.length;
			if (Math.abs(outer) < 1e-5) timing[handle] = Math.min(next[handle], t.length);
		} else if (handle === 'move') {
			timing.start = snap(t.start + next.start - old.start);
		} else {
			timing.start = map(t.start);
			timing.length = map(t.start + t.length) - timing.start;
			timing.offset = snap(t.offset * scale);
			timing.fadeIn = snap(t.fadeIn * scale);
			timing.fadeOut = snap(t.fadeOut * scale);
		}
		if (timing.length < 1000 / fps - 1e-5) throw Error('Keep at least one frame in every clip.');
		return { node, timing, original: t };
	});
}
