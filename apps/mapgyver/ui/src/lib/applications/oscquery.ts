import type { WorkbenchSession } from 'golden_ui';

export type OscJson = Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload'];

export type OscQueryService = {
	id: string;
	label: string;
	name: string | null;
	local: boolean;
};

export type OscQueryParameter = {
	path: string;
	description: string | null;
	type_tag: string | null;
	readable: boolean;
	writable: boolean;
	supported: boolean;
	trigger: boolean;
	numeric: boolean;
	automatic: boolean;
	value: OscJson[] | null;
	ranges: ({ min: OscJson; max: OscJson; values: OscJson[] } | null)[];
};

export type OscQuerySnapshot = {
	status: 'Unconfigured' | 'Waiting' | 'Ambiguous' | 'Offline' | 'Connected';
	detail: string | null;
	services: OscQueryService[];
	parameters: OscQueryParameter[];
	next: number | null;
};

export type OscActionTarget = { kind: 'Own' | 'Column' } | { kind: 'Group'; group: string };
export type OscEasing = 'Linear' | 'EaseIn' | 'EaseOut' | 'EaseInOut';
export type OscActionOperation =
	| { kind: 'Trigger' }
	| { kind: 'Set'; values: OscJson[] }
	| { kind: 'Animate'; values: OscJson[]; duration_ms: number; easing: OscEasing };
export type OscActionDefinition = {
	target: OscActionTarget;
	path: string;
	type_tag: string;
	operation: OscActionOperation;
};
export type OscAction = {
	id: string;
	target_valid: boolean;
	warning: string | null;
	definition: OscActionDefinition;
};
export type OscTargetChoice = { target: OscActionTarget; label: string; control: string | null };
export type OscActionSnapshot = { actions: OscAction[]; targets: OscTargetChoice[] };
export type OscActionEdit =
	| { kind: 'Add'; definition: OscActionDefinition }
	| { kind: 'Update'; action: string; definition: OscActionDefinition }
	| { kind: 'Remove'; action: string }
	| { kind: 'Move'; action: string; after: string | null };

export const oscTargetId = (target: OscActionTarget) =>
	target.kind === 'Group' ? target.group : target.kind;

export async function inspectOscActions(
	session: Pick<WorkbenchSession, 'invokeAppOperation'>,
	owner: string
) {
	return (await operation(session, 'actions', { owner }, 'background')) as OscActionSnapshot;
}

export async function editOscActions(
	session: Pick<WorkbenchSession, 'invokeAppOperation'>,
	owner: string,
	edit: OscActionEdit
) {
	await operation(session, 'edit-actions', { owner, edit }, 'user');
}

export async function inspectOscQuery(
	session: Pick<WorkbenchSession, 'invokeAppOperation'>,
	control: string,
	start: number,
	refresh: boolean
) {
	return (await operation(
		session,
		'inspect',
		{ control, refresh, start },
		'background'
	)) as OscQuerySnapshot;
}

function operation(
	session: Pick<WorkbenchSession, 'invokeAppOperation'>,
	name: string,
	payload: OscJson,
	activity: 'background' | 'user'
) {
	return session.invokeAppOperation(
		{
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.oscquery',
			operation: name,
			payload
		},
		undefined,
		{ activity }
	);
}

export type OscQueryFolder = {
	name: string;
	folders: OscQueryFolder[];
	parameters: OscQueryParameter[];
};

export function oscQueryTree(parameters: OscQueryParameter[]): OscQueryFolder {
	const root: OscQueryFolder = { name: '/', folders: [], parameters: [] };
	const folders = new Map<string, OscQueryFolder>();
	for (const parameter of parameters) {
		const names = parameter.path.slice(1).split('/');
		names.pop();
		let parent = root;
		let path = '';
		for (const name of names) {
			path += '/' + name;
			let folder = folders.get(path);
			if (!folder) {
				folder = { name, folders: [], parameters: [] };
				folders.set(path, folder);
				parent.folders.push(folder);
			}
			parent = folder;
		}
		parent.parameters.push(parameter);
	}
	return root;
}
