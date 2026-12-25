import { invoke } from '@tauri-apps/api/core';

export const proposalPlugin = 'plugin:mapgyver-media-preview|';

export const requestProposal = <T>(media: string, request: unknown, extra = {}) =>
	invoke<T>(proposalPlugin + 'media_proposal', { media, request, ...extra });

export type TimeRange = { startNs: string; lengthNs: string };
export type ReviewValue = { value: { kind: string; value?: unknown }; reference?: string };
type Item = {
	label: string;
	path: string[];
	kind: string;
	enabled: boolean;
	position?: number;
	time?: TimeRange;
	track?: {
		property?: string;
		target?: string;
		time?: TimeRange;
		endpoints?: [ReviewValue, ReviewValue];
	};
};
type Totals = { items: number; tracks: number };
export type Diagnostic = {
	code: string;
	severity: 'warning' | 'error' | 'info';
	constraint: boolean;
	source: string;
	subjects: string[];
	subjectPaths: string[][];
	time?: TimeRange;
	expected: string;
	actual: string;
	remedy?: string;
};
type FieldChange = { label: string; path: string[]; before: ReviewValue; after: ReviewValue };
export type ProposalReview = {
	canApply: boolean;
	diff: {
		before: Totals;
		after: Totals;
		items: {
			handle: string;
			before: Item | null;
			after: Item | null;
			changes: string[];
			fields: FieldChange[];
		}[];
		bindings?: { anchor: string[]; member: string[]; value: ReviewValue }[];
		diagnostics: Diagnostic[];
		replacements: { before: Item; after: Item }[];
		overrides: {
			item: Item;
			decision: 'keep-local' | 'accept-generated' | 'detach';
			field: FieldChange;
		}[];
	};
	resources: { outputPixels: number; instances?: number; rowTextureBytes?: number };
	provenance: {
		kind: 'manual' | 'tool' | 'generation';
		package: string;
		version: string;
		digest: string;
		source: string;
		view?: string;
		tool?: string;
		service?: string;
		provider?: string;
		model?: string;
		decisions?: {
			key: { contract: string; implementation: string };
			revision: string;
			path: string[];
		}[];
	};
};
