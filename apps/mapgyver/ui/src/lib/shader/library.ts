import { invoke } from '@tauri-apps/api/core';
import { appState } from 'golden_ui';
import type { LibraryShader } from '../media/generated/LibraryShader';
import type { ShaderLibraryEntry } from '../media/generated/ShaderLibraryEntry';
import type { ShaderLibraryPage } from '../media/generated/ShaderLibraryPage';
import type { ShaderLibraryThumbnail } from '../media/generated/ShaderLibraryThumbnail';

export type OnlineShaderSource = 'mapgyver' | 'isf' | 'isf_video' | 'fragcoord' | 'shadertoy';
export interface ShaderSelection {
	source: OnlineShaderSource;
	id: string;
}

const SHADER_ENTRY = 'application/x-mapgyver-shader-library-entry';
let drag: { selection: ShaderSelection; token: string; current: () => boolean } | null = null;

export const browseMapGyver = (refresh: boolean) =>
	invoke<ShaderLibraryEntry[]>('plugin:mapgyver-shader-library|browse_mapgyver', { refresh });

export const loadLibraryThumbnail = ({ source, id }: ShaderSelection, thumbnail: string) =>
	invoke<ShaderLibraryThumbnail>(
		`plugin:mapgyver-shader-library|load_${source}_thumbnail`,
		source === 'isf_video' ? { thumbnail } : { id }
	);

export const browseIsf = (refresh: boolean) =>
	invoke<ShaderLibraryEntry[]>('plugin:mapgyver-shader-library|browse_isf', { refresh });

export const browseIsfVideo = (query: string, offset: number) =>
	invoke<ShaderLibraryPage>('plugin:mapgyver-shader-library|browse_isf_video', { query, offset });

export const browseFragCoord = (query: string, offset: number) =>
	invoke<ShaderLibraryPage>('plugin:mapgyver-shader-library|browse_fragcoord', { query, offset });

export const browseShaderToy = (query: string, offset: number) =>
	invoke<ShaderLibraryPage>('plugin:mapgyver-shader-library|browse_shadertoy', { query, offset });

export const loadLibraryShader = ({ source, id }: ShaderSelection) =>
	invoke<LibraryShader>(`plugin:mapgyver-shader-library|load_${source}`, { id });

export function beginShaderDrag(event: DragEvent, selection: ShaderSelection): void {
	const transfer = event.dataTransfer;
	const session = appState.session;
	if (!transfer || !session || session.status !== 'connected' || session.loading.visible) return;
	const generation = session.snapshotGeneration;
	const token = crypto.randomUUID();
	drag = {
		selection,
		token,
		current: () => appState.session === session && session.snapshotGeneration === generation
	};
	transfer.effectAllowed = 'copy';
	transfer.setData(SHADER_ENTRY, token);
}

export function endShaderDrag(): void {
	drag = null;
}

export function matchesShaderDrag(event: DragEvent): boolean {
	return Boolean(drag?.current() && event.dataTransfer?.types.includes(SHADER_ENTRY));
}

export function readShaderDrop(event: DragEvent): ShaderSelection | null {
	return drag?.current() && event.dataTransfer?.getData(SHADER_ENTRY) === drag.token
		? drag.selection
		: null;
}
