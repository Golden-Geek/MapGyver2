import {
	appState,
	type CustomDropDestination,
	type FileDropDestination,
	type WorkbenchSession
} from 'golden_ui';
import { loadLibraryShader, readShaderDrop } from '../shader/library';
import type { LibraryShader } from './generated/LibraryShader';

export type MediaImport = { path: string } | { shader: LibraryShader };

export function canImportMedia(
	session: WorkbenchSession | null | undefined
): session is WorkbenchSession {
	return (
		session?.status === 'connected' && !session.loading.visible && !session.hasActiveEditSession
	);
}

export function captureMediaImport() {
	const session = appState.session;
	if (!canImportMedia(session)) return null;
	const generation = session.snapshotGeneration;
	return {
		session,
		current: () =>
			appState.session === session &&
			session.snapshotGeneration === generation &&
			canImportMedia(session)
	};
}

export function mediaFileDrop(
	feedback: Omit<FileDropDestination, 'drop'>,
	submit: (path: string, session: WorkbenchSession) => Promise<void>
): FileDropDestination | null {
	const context = captureMediaImport();
	if (!context) return null;
	return {
		...feedback,
		async drop(paths) {
			if (paths.length !== 1) throw new Error('Drop one file at a time.');
			if (context.current()) await submit(paths[0], context.session);
		}
	};
}

export function mediaAssetDrop(
	feedback: Omit<FileDropDestination, 'drop'>,
	submit: (input: MediaImport, session: WorkbenchSession) => Promise<void>
): { file: FileDropDestination | null; shader: CustomDropDestination | null } {
	const context = captureMediaImport();
	return {
		file: mediaFileDrop(feedback, (path, session) => submit({ path }, session)),
		shader: context && {
			...feedback,
			async drop(event, signal) {
				const selection = readShaderDrop(event);
				if (!selection) return;
				const shader = await loadLibraryShader(selection);
				if (!signal.aborted && context.current()) await submit({ shader }, context.session);
			}
		}
	};
}
