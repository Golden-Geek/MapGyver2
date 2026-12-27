import type { UiNodeDto } from 'golden_ui';

export function authoredRowLabel(label: string, key: string) {
	if (!key || (label !== key && !/^Row(?: \d+)*$/.test(label))) return label;
	const name = key
		.replace(/([a-z])([A-Z])/g, '$1 $2')
		.replace(/([a-zA-Z])(\d+)/g, '$1 $2')
		.replace(/[_./-]+/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
	return name ? name[0].toUpperCase() + name.slice(1) : label;
}

// Start at the collection. Descend through its organizing folders or its
// parented rows. Fixed fields and separate collections are never row children.
export function authoredRows(
	parent: UiNodeDto,
	children: (node: UiNodeDto) => UiNodeDto[],
	nodeHierarchy = false
) {
	const rows: { node: UiNodeDto; folders: UiNodeDto[] }[] = [];
	function visit(owner: UiNodeDto, folders: UiNodeDto[]) {
		for (const node of children(owner)) {
			if (nodeHierarchy) {
				if (node.node_type !== 'folder' || node.user_role !== 'itemRoot') continue;
				rows.push({ node, folders });
				visit(node, [...folders, node]);
			} else if (node.node_type === 'folder' && node.user_role === 'regular') {
				visit(node, [...folders, node]);
			} else rows.push({ node, folders });
		}
	}
	visit(parent, []);
	return rows;
}
