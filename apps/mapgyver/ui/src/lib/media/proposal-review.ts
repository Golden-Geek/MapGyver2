import { invoke } from '@tauri-apps/api/core';

export const proposalPlugin = 'plugin:mapgyver-media-preview|';

export const requestProposal = <T>(media: string, request: unknown, extra = {}) =>
	invoke<T>(proposalPlugin + 'media_proposal', { media, request, ...extra });

type Address = { handle: string; fields: string[] };
type Snapshot = {
	items: { handle: string; label: string }[];
	fields: { at: Address; label: string; value: { kind: string; value?: unknown } }[];
};

export type ProposalReview = {
	changes: { kind: string; at?: Address; handle?: string; label?: string }[];
	before: Snapshot;
	after: Snapshot;
};
