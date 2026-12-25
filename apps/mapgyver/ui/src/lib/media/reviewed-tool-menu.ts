export type MenuValue = string | number | number[] | boolean;
type Field = { key: string; label: string; required: boolean };
export type MenuField = Field &
	(
		| { kind: 'number' | 'integer'; unit: string; min: number; max: number; default?: number }
		| { kind: 'vector'; unit: string; min: number[]; max: number[]; default?: number[] }
		| { kind: 'color'; default?: number[] }
		| { kind: 'bool'; default?: boolean }
		| { kind: 'enum'; choices: string[]; default?: string }
		| { kind: 'reference'; choices: { key: string; label: string }[] }
	);

export type MenuOption = {
	key: string;
	label: string;
	source?: string;
	detail?: string;
	inputs: MenuField[];
};

export type MenuGroup = {
	key: string;
	label: string;
	limit: number;
	targetGroup?: string;
	targets?: { key: string; label: string }[];
	inputs: MenuField[];
	options: MenuOption[];
};

export type ReviewedToolMenu = { groups: MenuGroup[] };

export function defaults(fields: MenuField[]): Record<string, MenuValue> {
	return Object.fromEntries(
		fields.flatMap((field) => {
			if ('default' in field && field.default !== undefined) return [[field.key, field.default]];
			if (field.kind === 'bool' && field.required) return [[field.key, false]];
			return [];
		})
	);
}
