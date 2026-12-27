import type { GraphState, UiNodeDto } from 'golden_ui';
import { isMediaSource } from './tree';

const itemIdentity = (node: UiNodeDto) =>
	node.user_role === 'itemRoot' ? node.uuid : node.decl_id;

function referenceIdentity(graph: GraphState, target: UiNodeDto) {
	const path = [];
	let node: UiNodeDto | undefined = target;
	while (node) {
		path.push(itemIdentity(node));
		if (node.user_role === 'itemRoot') break;
		node = graph.nodesById.get(graph.parentById.get(node.node_id) ?? -1);
	}
	return path;
}

/** Thumbnail inputs include the media tree and the sources it references. */
export function mediaThumbnailRevisions(graph: GraphState, manager: UiNodeDto) {
	const catalog = new Map<number, UiNodeDto>();
	const pending = [...manager.children].reverse();
	while (pending.length) {
		const node = graph.nodesById.get(pending.pop()!);
		if (!node) continue;
		if (isMediaSource(node)) catalog.set(node.node_id, node);
		if (node.node_type === 'mapgyver.media.folder') pending.push(...[...node.children].reverse());
	}

	const entries = new Map<number, [number, number]>();
	const revisions = new Map<string, string>();
	for (const media of catalog.values()) {
		let hash = 2166136261;
		let check = 5381;
		const visited = new Set<number>();
		const inputs = [media.node_id];
		while (inputs.length) {
			const id = inputs.pop()!;
			if (visited.has(id)) continue;
			visited.add(id);
			const node = graph.nodesById.get(id);
			if (!node) continue;
			const param = node.data.kind === 'parameter' ? node.data.param : undefined;
			const value = param?.value;
			const parent = graph.nodesById.get(graph.parentById.get(id) ?? -1);
			if (
				value?.kind === 'trigger' ||
				param?.read_only ||
				(parent?.node_type === 'golden.timeline.sequence' &&
					['position_ms', 'preview_position_ms', 'cues'].includes(node.decl_id))
			)
				continue;

			const children: UiNodeDto[] = [];
			const items: UiNodeDto[] = [];
			for (const childId of node.children) {
				const child = graph.nodesById.get(childId);
				if (!child) continue;
				// Loading places declarations before authored siblings. Channel position and
				// the relative order of authored items still affect rendering.
				const list =
					child.user_role === 'itemRoot' && node.node_type !== 'mapgyver.media.channels'
						? items
						: children;
				list.push(child);
			}
			children.push(...items);
			const target =
				value?.kind === 'reference' ? graph.nodesById.getByUuid(value.uuid) : undefined;
			let entry = entries.get(id);
			if (entry === undefined) {
				// Golden can recreate unchanged declaration children with new UUIDs on load.
				const input = JSON.stringify([
					itemIdentity(node),
					node.decl_id,
					node.node_type,
					node.authored_type,
					node.meta.enabled,
					children.map(itemIdentity),
					value?.kind === 'reference'
						? [target ? referenceIdentity(graph, target) : value.uuid, value.projection]
						: value
				]);
				let first = 2166136261;
				let second = 5381;
				for (let index = 0; index < input.length; index++) {
					const character = input.charCodeAt(index);
					first = Math.imul(first ^ character, 16777619);
					second = Math.imul(second, 33) ^ character;
				}
				entry = [first, second];
				entries.set(id, entry);
			}
			hash = Math.imul(hash ^ entry[0], 16777619);
			check = Math.imul(check, 33) ^ entry[1];
			if (target) {
				// A channel or reference output derives its pixels from its owning media.
				let owner = target.node_id;
				if (
					target.node_type === 'mapgyver.media.channel' ||
					target.node_type === 'mapgyver.media.reference.output'
				) {
					for (
						let ancestor = graph.parentById.get(owner);
						ancestor !== undefined;
						ancestor = graph.parentById.get(ancestor)
					) {
						if (catalog.has(ancestor)) {
							owner = ancestor;
							break;
						}
					}
				}
				inputs.push(owner);
			}
			for (let index = children.length - 1; index >= 0; index--) {
				inputs.push(children[index].node_id);
			}
		}
		revisions.set(media.uuid, `${hash >>> 0}.${check >>> 0}`);
	}
	return revisions;
}
