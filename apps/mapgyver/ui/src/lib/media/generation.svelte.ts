import {
	appState,
	generateFromExtension,
	type GenerationAction,
	type WorkbenchSession,
	type UiNodeDto
} from 'golden_ui';
import { MEDIA_NAMESPACE } from './generated/constants';

type Data = Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload'];
type Inputs = {
	guard: { owner: GenerationAction['owner'] };
	service: string;
	provider: string;
	model: string;
	input: Record<string, unknown>;
};
type Clip = { layer: number; label: string; startFrame: number; endFrame: number; fields: Data };
type Output = {
	summary: string;
	warnings: string[];
	issues: string[];
	proposal?: unknown;
	repairLimit?: number;
	settings?: Record<string, Data>;
	layers?: { label: string; fields: Data }[];
	clips?: Clip[];
};

function operation(session: WorkbenchSession, operation: string, payload: Data) {
	return session.invokeAppOperation(
		{ kind: 'invokeAppOperation', namespace: MEDIA_NAMESPACE, operation, payload },
		undefined,
		{ activity: operation === 'applyExtensionPatch' ? 'user' : 'background' }
	);
}

export function hasGeneration(session: WorkbenchSession, media: string) {
	return operation(session, 'hasMediaGeneration', { media }).then((value) => value === true);
}

// Only the trusted caller supplies the target and guard. A package can only
// describe settings, layer and clip fields in its own schemas.
function buildPatch(media: string, guard: Inputs['guard'], output: Output) {
	const layers = output.layers?.map(({ label, fields }) => ({
		label,
		fields,
		clips: [] as Omit<Clip, 'layer'>[]
	}));
	for (const { layer, label, fields, startFrame, endFrame } of output.clips ?? []) {
		if (!Number.isInteger(layer) || !layers?.[layer])
			throw Error('The package returned an unknown layer.');
		layers[layer].clips.push({ label, fields, startFrame, endFrame });
	}
	return { media, guard, settings: output.settings ?? {}, ...(layers ? { layers } : {}) };
}

class Generation {
	readonly session: WorkbenchSession;
	readonly media: string;
	readonly title: string;
	readonly project: WorkbenchSession['projectGeneration'];
	readonly controller = new AbortController();
	source = $state.raw<Inputs>();
	result = $state.raw<Output>();
	phase = $state<'loading' | 'ready' | 'generating' | 'review' | 'applying' | 'failed'>('loading');
	error = $state('');
	tokens = $state({ input: 0, output: 0 });
	rounds = $state(0);
	private stopped = $state(false);
	get canRepair() {
		const result = this.result;
		return !!(
			result?.proposal &&
			!this.stopped &&
			(result.issues.length || result.warnings.length) &&
			this.rounds < Math.min(5, result.repairLimit ?? 0)
		);
	}
	private patch?: ReturnType<typeof buildPatch>;
	constructor(session: WorkbenchSession, node: UiNodeDto) {
		this.session = session;
		this.media = node.uuid;
		this.title = node.meta.label;
		this.project = session.projectGeneration;
	}
	current() {
		return (
			appState.session === this.session &&
			this.project === this.session.projectGeneration &&
			this.session.status === 'connected' &&
			!this.session.loading.visible &&
			!this.controller.signal.aborted
		);
	}
	private fail(e: unknown) {
		this.error = e instanceof Error ? e.message : String(e);
		this.phase = 'failed';
	}
	async load() {
		try {
			this.source = (await operation(this.session, 'mediaGenerationInputs', {
				media: this.media
			})) as Inputs;
			if (!this.source.model) throw Error('Select a model under Preferences → AI Providers.');
			this.phase = 'ready';
		} catch (e) {
			this.fail(e);
		}
	}
	async generate() {
		const source = this.source;
		if (!source || !this.current() || !['ready', 'review'].includes(this.phase)) return;
		const previous = this.result?.proposal;
		if (this.phase === 'review' && !this.canRepair) return;
		this.phase = 'generating';
		try {
			// Reject edits made while reviewing the disclosure before any data leaves the app.
			const check = (await operation(this.session, 'mediaGenerationInputs', {
				media: this.media
			})) as Inputs;
			if (!this.current()) return;
			if (JSON.stringify(check) !== JSON.stringify(source))
				throw Error('The media or provider changed. Open generation again.');
			if (previous) this.rounds++;
			const reply = await generateFromExtension(
				this.session,
				{
					owner: source.guard.owner,
					service: source.service,
					input: previous ? { ...source.input, previous } : source.input,
					expected: [source.provider, source.model]
				},
				this.controller.signal
			);
			if (!this.current()) return;
			this.tokens.input += reply.usage.inputTokens;
			this.tokens.output += reply.usage.outputTokens;
			const result = reply.output as Output;
			if (
				!result ||
				typeof result.summary !== 'string' ||
				!Array.isArray(result.issues) ||
				!Array.isArray(result.warnings)
			)
				throw Error('Invalid generation result.');
			if (this.patch && result.issues.length) {
				throw Error('The repair failed validation. ' + result.issues[0]);
			}
			if (
				previous &&
				this.result &&
				JSON.stringify([result.issues, result.warnings]) ===
					JSON.stringify([this.result.issues, this.result.warnings])
			) {
				this.stopped = true;
				this.error = 'The model returned the same diagnostics. Further repairs have stopped.';
			}
			if (!result.issues.length) {
				const patch = buildPatch(this.media, source.guard, result);
				await operation(this.session, 'validateExtensionPatch', patch);
				this.patch = patch;
			}
			this.result = result;
			this.phase = 'review';
		} catch (e) {
			if (this.patch && this.current()) {
				this.stopped = true;
				this.error =
					'Showing the previous valid proposal. ' + (e instanceof Error ? e.message : String(e));
				this.phase = 'review';
			} else this.fail(e);
		}
	}
	async apply() {
		if (!this.patch || !this.current() || this.phase !== 'review') return;
		this.phase = 'applying';
		try {
			await operation(this.session, 'applyExtensionPatch', this.patch);
			if (generation.current === this) generation.current = undefined;
		} catch (e) {
			this.fail(e);
		}
	}
	close() {
		if (this.phase === 'applying') return;
		this.controller.abort();
		if (generation.current === this) generation.current = undefined;
	}
}

export const generation = $state<{ current?: Generation }>({});
export function openGeneration(session: WorkbenchSession, node: UiNodeDto) {
	if (generation.current || session.getNodeData(node.node_id)?.uuid !== node.uuid) return;
	const job = new Generation(session, node);
	generation.current = job;
	void job.load();
}
