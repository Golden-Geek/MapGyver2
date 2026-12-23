import type { NodeId, UiNodeDto, WorkbenchSession } from 'golden_ui';
import { authoredRowLabel } from './authored-rows.ts';

type Numeric = Record<string, number | number[]>;
type FocusFolder = { id: string; label: string };
export type FocusRow = {
	id: string;
	label: string;
	name: string;
	group?: string;
	folders?: FocusFolder[];
	enabled?: boolean;
	context?: Record<string, Numeric>;
	clip?: string;
	property?: string;
	blend?: string;
	start?: number;
	duration?: number;
	values: Record<string, Numeric>;
};
type Change = { slot: number; field: string; value: number[] };
export function displayRow(row: FocusRow) {
	return row.property
		? row.name +
				' · ' +
				row.property +
				' · ' +
				Number(row.start?.toFixed(4)) +
				' s · ' +
				Number(row.duration?.toFixed(4)) +
				' s long'
		: authoredRowLabel(row.label, row.name) + (row.enabled === false ? ' · Disabled' : '');
}

type FocusBranch = {
	target?: FocusRow;
	targets: string[];
	selectable: boolean;
	search: string;
};

/** Project only the authored paths that lead to targets approved by the host. */
export function focusHierarchy(
	graph: WorkbenchSession['graph']['state'],
	media: string,
	rows: FocusRow[]
) {
	const byId = new Map(rows.map((row) => [row.id, row]));
	const branches = new Map<NodeId, FocusBranch>();
	const paths = new Set<NodeId>();
	let root: NodeId | null = null;
	for (const node of graph.nodesById.values()) {
		const target = byId.get(node.uuid);
		if (!target) continue;
		const ancestors: UiNodeDto[] = [];
		let parent = graph.nodesById.get(graph.parentById.get(node.node_id) ?? -1);
		while (parent && parent.uuid !== media) {
			ancestors.push(parent);
			parent = graph.nodesById.get(graph.parentById.get(parent.node_id) ?? -1);
		}
		if (!parent) continue;
		root = parent.node_id;
		paths.add(root);
		const labels: string[] = [];
		for (const ancestor of ancestors.reverse()) {
			paths.add(ancestor.node_id);
			const visible = target.clip
				? ancestor.node_type.startsWith('golden.timeline.')
				: ancestor.node_type === 'folder' &&
					!['parameters', 'extension_settings'].includes(ancestor.decl_id);
			if (!visible) continue;
			labels.push(ancestor.meta.label);
			let branch = branches.get(ancestor.node_id);
			if (!branch) {
				branch = { targets: [], selectable: !target.clip, search: labels.join(' ').toLowerCase() };
				branches.set(ancestor.node_id, branch);
			}
			branch.targets.push(target.id);
		}
		branches.set(node.node_id, {
			target,
			targets: [target.id],
			selectable: true,
			search: [...labels, displayRow(target), target.name, target.group ?? '']
				.join(' ')
				.toLowerCase()
		});
	}
	return { root, branches, paths };
}

export function selection(session: WorkbenchSession, rows: FocusRow[]) {
	const ids = new Set<string>();
	for (const selected of session.selectedNodesIds) {
		let node = session.getNodeData(selected);
		while (node) {
			const uuid = node.uuid;
			const targets = rows.filter(
				(row) =>
					row.id === uuid || row.clip === uuid || row.folders?.some((folder) => folder.id === uuid)
			);
			if (targets.length) {
				for (const target of targets) ids.add(target.id);
				break;
			}
			const parent = session.graph.state.parentById.get(node.node_id);
			if (parent == null) break;
			node = session.getNodeData(parent);
		}
	}
	return [...ids];
}

// Explicit group names expand to their members. Duplicate names are resolved
// by checking the intended rows, never by taking the first name match.
export function resolveFocus(rows: FocusRow[], picked: string[], prompt: string) {
	const approved = new Set(picked);
	const errors: string[] = [];
	const references = new Set<string>();
	const lower = (s: string) => s.toLowerCase();
	for (const match of prompt.matchAll(
		/(?:^|[\s,(])@(?:(group|track):)?(?:"([^"\n]+)"|([\w-]+(?:\.[\w-]+)*))/gi
	)) {
		const kind = lower(match[1] ?? ''),
			key = lower(match[2] ?? match[3]);
		const candidates = rows.filter((r) =>
			kind === 'group'
				? !r.clip &&
					(lower(r.group ?? '') === key ||
						r.folders?.some(
							(folder, depth, path) =>
								lower(folder.label) === key ||
								lower(
									path
										.slice(0, depth + 1)
										.map((part) => part.label)
										.join('/')
								) === key
						))
				: kind === 'track'
					? !!r.clip && (lower(r.name + '.' + r.property) === key || lower(r.name) === key)
					: !r.clip && lower(r.name) === key
		);
		const mention = match[0].slice(match[0].indexOf('@'));
		if (!candidates.length) errors.push('Unknown target ' + mention);
		else if (kind !== 'group' && candidates.length > 1) {
			if (!candidates.some((r) => approved.has(r.id)))
				errors.push('Choose which rows match ' + mention);
		} else for (const row of candidates) references.add(row.id);
	}
	const wholeScene = !approved.size && !references.size && !errors.length;
	const objects = rows.filter((row) => !row.clip);
	const targets = wholeScene
		? objects.length
			? objects
			: rows
		: rows.filter((row) => approved.has(row.id) || references.has(row.id));
	return { targets, references, errors, wholeScene };
}

function numbers(value: Numeric) {
	const raw = Object.values(value)[0];
	return Array.isArray(raw) ? raw : [raw];
}

export function focusedInput(prompt: string, targets: FocusRow[]) {
	return {
		prompt: prompt.trim(),
		rows: targets.map(
			({ name, property, blend, start, duration, group, values, enabled, context }) => ({
				name,
				...(context && {
					enabled,
					context: Object.fromEntries(
						Object.entries(context).map(([field, value]) => [field, numbers(value)])
					)
				}),
				...(group && { group }),
				...(property && { property, start, duration }),
				...(blend && { blend }),
				values: Object.fromEntries(
					Object.entries(values).map(([field, value]) => [field, numbers(value)])
				)
			})
		)
	};
}

// Compare stable keys, never folder order. Clips and disabled values stay local.
export function sceneContext(baseline: string[], rows: FocusRow[]) {
	const objects = rows.filter((row) => !row.clip);
	const names = new Set(objects.map((row) => row.name));
	const before = new Set(baseline);
	return {
		rows: focusedInput(
			'',
			objects.filter((r) => r.enabled !== false)
		).rows,
		added: [...names].filter((name) => !before.has(name)),
		disabled: objects.filter((r) => r.enabled === false).map((r) => r.name),
		removed: [...before].filter((name) => !names.has(name))
	};
}

export function focusedChanges(result: unknown, targets: FocusRow[]) {
	const reply = result as { changes: Change[]; issue?: string };
	if (typeof reply?.issue === 'string' && reply.issue) throw Error(reply.issue);
	if (!Array.isArray(reply?.changes) || !reply.changes.length)
		throw Error('The model returned no changes.');
	const seen = new Set<string>();
	const changes = reply.changes
		.map(({ slot, field, value }) => {
			const row = targets[slot],
				key = slot + '/' + field;
			if (
				!Number.isInteger(slot) ||
				!row ||
				typeof field !== 'string' ||
				!Object.hasOwn(row.values, field) ||
				seen.has(key)
			)
				throw Error('Duplicate field or change outside the selected scope.');
			seen.add(key);
			const before = row.values[field];
			const [kind] = Object.keys(before);
			if (
				!Array.isArray(value) ||
				!value.every(Number.isFinite) ||
				value.length !== numbers(before).length
			)
				throw Error('Invalid numeric value for ' + field);
			return { slot, field, before, value: { [kind]: value.length === 1 ? value[0] : value } };
		})
		.filter((c) => JSON.stringify(c.before) !== JSON.stringify(c.value));
	if (!changes.length) throw Error('The proposed values already match the selection.');
	return { scope: targets.map((t) => t.id), changes };
}
