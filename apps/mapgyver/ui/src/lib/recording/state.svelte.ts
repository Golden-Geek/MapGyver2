import { getContext, setContext, untrack } from 'svelte';
import {
	appState,
	getPanelById,
	getPanelByType,
	showPanel,
	type UiNodeDto,
	type WorkbenchSession
} from 'golden_ui';
import { useDocumentSelection } from '../selection.svelte';
import type { RecorderEdit } from './generated/RecorderEdit';
import type { RecorderSnapshot } from './generated/RecorderSnapshot';

const key = Symbol('mapgyver-recorder');
const namespace = 'mapgyver.recorder';
export const recorderTrackType = 'mapgyver.recorder.track';

function parameter(session: WorkbenchSession, node: UiNodeDto, declaration: string) {
	const child = node.children
		.map((id) => session.getNodeData(id))
		.find((child) => child?.decl_id === declaration);
	return child?.data.kind === 'parameter' ? child.data.param.value : null;
}

export function provideRecorder() {
	const selection = useDocumentSelection();
	let snapshot = $state.raw<RecorderSnapshot | null>(null);
	let error = $state<string | null>(null);
	let pending = $state(false);
	let revision = 0;
	const phase = $derived(snapshot?.status.phase ?? 'idle');
	const canStop = $derived(phase === 'arming' || phase === 'recording');
	const session = $derived(appState.session);
	const root = $derived(snapshot && session?.graph.state.nodesById.getByUuid(snapshot.recorder));
	const tracks = $derived(
		root?.children
			.map((id) => session?.getNodeData(id))
			.filter((node): node is UiNodeDto => node?.node_type === recorderTrackType) ?? []
	);
	const startBlock = $derived.by(() => {
		if (!snapshot || !session || !root) return 'Waiting for Recorder…';
		if (!snapshot.supported) return 'Recording is unavailable in this build';
		if (!session.isNodeEnabledInHierarchy(root.node_id)) return 'Enable the Recorder first';
		const enabledTracks = tracks.filter((track) => session.isNodeEnabledInHierarchy(track.node_id));
		const hasAudio = ['audio_left', 'audio_right'].some((field) => {
			const lane = parameter(session, root, field);
			return lane?.kind === 'int' && lane.value > 0;
		});
		if (!hasAudio && !enabledTracks.length)
			return 'Add an enabled video track or assign a virtual audio output in Recorder settings';
		for (const track of enabledTracks) {
			const source = parameter(session, track, 'source');
			if (source?.kind !== 'reference' || !session.graph.state.nodesById.getByUuid(source.uuid))
				return `Choose a source for ${track.meta.label}`;
		}
		return null;
	});

	function openSettings() {
		if (snapshot && selection.select(snapshot.recorder))
			showPanel({ panelType: 'inspector', position: { direction: 'right' } });
	}

	function openPanelAndSettings() {
		const recorderPanel = getPanelByType('recorder');
		if (recorderPanel) recorderPanel.setActive();
		else {
			// A tab recreated through the panel menu does not keep its original ID.
			const dock =
				getPanelById('media-manager') ??
				getPanelByType('mediaManager') ??
				getPanelByType('screenManager');
			showPanel({
				panelType: 'recorder',
				position: dock
					? { referencePanelId: dock.panelId, direction: 'within' }
					: { direction: 'left' },
				initialWidth: dock ? undefined : 240
			});
		}
		openSettings();
	}

	async function inspect(session: WorkbenchSession, current: () => boolean) {
		const request = ++revision;
		try {
			const next = (await session.invokeAppOperation(
				{ kind: 'invokeAppOperation', namespace, operation: 'inspect', payload: null },
				undefined,
				{ activity: 'background' }
			)) as RecorderSnapshot;
			if (current() && request === revision) snapshot = next;
		} catch {
			// A connection transition or an older host can briefly leave the Recorder unavailable.
		}
	}

	$effect(() => {
		const session = appState.session;
		const generation = session?.snapshotGeneration;
		const connected = session?.status === 'connected';
		const loading = session?.loading.visible;
		snapshot = null;
		error = null;
		pending = false;
		if (!session || !connected || loading) return;
		let cancelled = false;
		let timer: ReturnType<typeof setTimeout>;
		const current = () =>
			!cancelled && session === appState.session && session.snapshotGeneration === generation;
		async function poll() {
			await inspect(session!, current);
			if (current()) timer = setTimeout(poll, 350);
		}
		untrack(() => void poll());
		return () => {
			cancelled = true;
			clearTimeout(timer);
		};
	});

	async function edit(kind: RecorderEdit['kind'], source: string | null = null) {
		const session = appState.session;
		const recorder = snapshot?.recorder;
		const generation = session?.snapshotGeneration;
		const current = () =>
			session === appState.session && session?.snapshotGeneration === generation;
		if (
			!session ||
			!recorder ||
			pending ||
			session.loading.visible ||
			(kind === 'start' && startBlock)
		)
			return null;
		const payload: RecorderEdit =
			kind === 'addTrack' ? { kind, recorder, source } : { kind, recorder };
		pending = true;
		error = null;
		try {
			const result = await session.invokeAppOperation({
				kind: 'invokeAppOperation',
				namespace,
				operation: 'edit',
				payload
			});
			await inspect(session, current);
			return current() ? result : null;
		} catch (reason) {
			if (current()) error = reason instanceof Error ? reason.message : String(reason);
			return null;
		} finally {
			if (current()) pending = false;
		}
	}

	const state = {
		get snapshot() {
			return snapshot;
		},
		get error() {
			return error;
		},
		get pending() {
			return pending;
		},
		get phase() {
			return phase;
		},
		get canStop() {
			return canStop;
		},
		get startBlock() {
			return startBlock;
		},
		get root() {
			return root;
		},
		get tracks() {
			return tracks;
		},
		edit,
		openSettings,
		openPanelAndSettings
	};
	setContext(key, state);
	return state;
}

export function useRecorder() {
	return getContext<ReturnType<typeof provideRecorder>>(key);
}
