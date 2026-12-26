import { captureFrame, verifyFrame, type Frame, type FrameEdit } from './frame-guides';
import { attachments, sheet, type Reference } from './references';
import { draftPreview } from './draft-preview';
import {
	type FocusRow,
	resolveFocus,
	sceneContext,
	selection,
	focusedInput,
	focusedChanges
} from './focus';
import {
	appState,
	generateFromExtension,
	type GenerationAction,
	type ParamValue,
	type WorkbenchSession,
	type UiNodeDto
} from 'golden_ui';
import { MEDIA_NAMESPACE } from './generated/constants';
import { invoke } from '@tauri-apps/api/core';
import { proposalPlugin, requestProposal, type ProposalReview } from './proposal-review';

type Data = Parameters<WorkbenchSession['invokeAppOperation']>[0]['payload'];
type Inputs = {
	reviewed?: boolean;
	frameGuides?: boolean;
	referenceImages?: boolean;
	repairs?: boolean;
	sceneBaseline?: string[];
	focusService?: string;
	focusRows?: FocusRow[];
	guard: { owner: GenerationAction['owner']; history: string; sequence?: string };
	service: string;
	provider: string;
	model: string;
	textFields: { key: string; path: string[]; label: string }[];
	input: Record<string, unknown> & { frameSize?: { width: number; height: number } };
};
export const ratios = { '16:9': 16 / 9, '16:10': 16 / 10, '4:3': 4 / 3, '2.35:1': 2.35 };
export type Ratio = keyof typeof ratios | 'Custom';

function putText(settings: Record<string, Data>, path: string[], value: string) {
	let parent = settings;
	for (const segment of path.slice(0, -1)) {
		const entry = (parent[segment] ??= { folder: Object.create(null) }) as {
			folder: Record<string, Data>;
		};
		parent = entry.folder;
	}
	parent[path.at(-1)!] = { parameter: { Str: value } };
}
type Clip = { layer: number; label: string; startFrame: number; endFrame: number; fields: Data };
type Output = {
	summary: string;
	warnings: string[];
	issues: string[];
	proposal?: unknown;
	repairLimit?: number;
	allowImageReview?: boolean;
	reviewFrames?: number[];
	settings?: Record<string, Data>;
	layers?: { label: string; fields: Data }[];
	clips?: Clip[];
};

function operation(session: WorkbenchSession, operation: string, payload: Data) {
	return session.invokeAppOperation(
		{ kind: 'invokeAppOperation', namespace: MEDIA_NAMESPACE, operation, payload },
		undefined,
		{
			activity: ['applyExtensionPatch', 'editSpatialMotion', 'editGenerationInputs'].includes(
				operation
			)
				? 'user'
				: 'background'
		}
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

// Session-only timings by service, provider, model and action. Never keep
// prompts, images or project identifiers. Model work can vary substantially.
const timings = new Map<string, number[]>();
function remember(key: string, seconds: number) {
	const samples = [...(timings.get(key) ?? []), seconds].slice(-5);
	timings.delete(key);
	if (timings.size >= 32) timings.delete(timings.keys().next().value!);
	timings.set(key, samples);
}
export class Generation {
	started = $state(0);
	estimate = $state(0);
	task = $state('');
	progress = $state.raw<{ done: number; total: number; frame: number; image: string }>();
	readonly session: WorkbenchSession;
	readonly media: string;
	readonly title: string;
	readonly project: WorkbenchSession['projectGeneration'];
	readonly controller = new AbortController();
	source = $state.raw<Inputs>();
	savingAiPreference = $state(false);
	references = $state.raw<Reference[]>([]);
	referencePage = $state<'edit' | 'share'>();
	reading = $state(false);
	get duration() {
		return typeof this.source?.input.duration === 'number' ? this.source.input.duration : 0;
	}
	get validReferences() {
		return (
			!this.reading &&
			this.references.every(
				(entry) =>
					entry.marks.every(
						(mark) => mark.depth == null || (Number.isFinite(mark.depth) && mark.depth > 0.02)
					) &&
					(entry.at == null ||
						(Number.isFinite(entry.at) && entry.at >= 0 && entry.at <= this.duration))
			)
		);
	}
	request() {
		if (
			!this.current() ||
			this.savingAiPreference ||
			!this.source?.model ||
			!this.validReferences ||
			this.referencePage === 'edit'
		)
			return;
		if (this.references.length && this.referencePage !== 'share') {
			this.referencePage = 'share';
			return;
		}
		const images =
			this.referencePage === 'share' && this.source?.referenceImages ? this.references : [];
		this.referencePage = undefined;
		if (this.phase === 'focus') return this.suggest(images);
		if (this.phase === 'ready') return this.generate(false, images);
		if (this.phase === 'review' && this.source.reviewed) return this.repairReviewed(images);
	}
	shareScene = $state(false);
	scene = $state.raw<ReturnType<typeof sceneContext>>();
	rows = $state.raw<FocusRow[]>([]);
	picked = $state<string[]>([]);
	prompt = $state('');
	filter = $state('');
	diff = $state.raw<ReturnType<typeof focusedChanges>>();
	get scope() {
		return resolveFocus(this.rows, this.picked, this.prompt);
	}
	get canEdit() {
		return !!this.prompt.trim() && !!this.scope.targets.length && !this.scope.errors.length;
	}
	get canConfigureAi() {
		return (this.phase === 'ready' || this.phase === 'focus') && !this.referencePage;
	}
	private async readSource(): Promise<Inputs> {
		return (await operation(this.session, 'mediaGenerationInputs', {
			media: this.media
		})) as Inputs;
	}
	async changeAiPreference(
		node: UiNodeDto,
		value: ParamValue,
		destination: Pick<Inputs, 'provider' | 'model'>
	) {
		const source = this.source;
		if (
			!source ||
			!this.current() ||
			!this.canConfigureAi ||
			this.savingAiPreference ||
			node.data.kind !== 'parameter' ||
			this.session.hasActiveEditSession
		)
			return;
		const behaviour = node.data.param.event_behaviour;
		this.savingAiPreference = true;
		this.error = '';
		const changed = 'The media or provider settings changed. Open generation again.';
		try {
			await this.session.runEditBarrier(async () => {
				if (JSON.stringify(await this.readSource()) !== JSON.stringify(source))
					throw Error(changed);
				if (!this.current() || this.session.getNodeData(node.node_id)?.uuid !== node.uuid) return;
				let history: number | undefined;
				await this.session.sendIntent(
					{ kind: 'setParam', node: node.node_id, value, behaviour },
					([ack]) => {
						if (ack?.status === 'applied') history = ack.history?.current_history_state_id;
					}
				);
				if (history === undefined) throw Error('Could not save the AI setting.');
				const updated = await this.readSource();
				if (!this.current()) return;
				// The preference write advances shared history. Keep every other scene guard.
				const expected = {
					...source,
					...destination,
					guard: { ...source.guard, history: String(history) }
				};
				if (JSON.stringify(updated) !== JSON.stringify(expected)) throw Error(changed);
				this.source = updated;
			});
		} catch (error) {
			if (this.current()) this.error = error instanceof Error ? error.message : String(error);
		} finally {
			this.savingAiPreference = false;
		}
	}
	private async readRows() {
		const { focusRows, ...source } = (await operation(this.session, 'mediaGenerationInputs', {
			media: this.media,
			focus: true
		})) as Inputs;
		if (!focusRows || JSON.stringify(source) !== JSON.stringify(this.source))
			throw Error('The media or provider changed. Open generation again.');
		return focusRows;
	}
	async focus() {
		if (!this.current() || this.phase !== 'ready' || this.dirty || this.savingAiPreference) return;
		this.phase = 'loading';
		try {
			this.rows = await this.readRows();
			if (!this.current()) return;
			this.picked = selection(this.session, this.rows);
			this.phase = 'focus';
		} catch (e) {
			this.fail(e);
		}
	}
	private async suggest(images: Reference[]) {
		const source = this.source;
		if (!source?.focusService || !this.current() || this.phase !== 'focus' || !this.canEdit) return;
		const { targets, wholeScene } = this.scope;
		const { metadata, reviewImages } = attachments(images);
		const input = { ...focusedInput(this.prompt, targets), ...metadata };
		this.error = '';
		this.task = wholeScene ? 'Revising scene' : 'Revising selected targets';
		this.estimate = 0;
		this.started = performance.now();
		this.phase = 'generating';
		try {
			if (JSON.stringify(await this.readRows()) !== JSON.stringify(this.rows))
				throw Error('The selection changed. Open generation again.');
			if (!this.current()) return;
			const reply = await generateFromExtension(
				this.session,
				{
					owner: source.guard.owner,
					service: source.focusService,
					input,
					reviewImages,
					expected: [source.provider, source.model]
				},
				this.controller.signal
			);
			if (!this.current()) return;
			this.phase = 'validating';
			this.tokens.input += reply.usage.inputTokens;
			this.tokens.output += reply.usage.outputTokens;
			const focus = focusedChanges(reply.output, targets);
			const patch = { media: this.media, guard: source.guard, settings: {}, focus };
			await operation(this.session, 'validateExtensionPatch', patch);
			if (!this.current()) return;
			this.diff = focus;
			this.phase = 'focused';
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
			this.phase = 'focus';
		}
	}
	async applySelection() {
		if (!this.current() || this.phase !== 'focused' || !this.source || !this.diff) return;
		this.phase = 'applying';
		try {
			await operation(this.session, 'applyExtensionPatch', {
				media: this.media,
				guard: this.source.guard,
				settings: {},
				focus: this.diff
			});
			if (generation.current === this) generation.current = undefined;
		} catch (e) {
			this.fail(e);
		}
	}
	fields = $state<Record<string, string>>({});
	ratio = $state<Ratio>('Custom');
	width = $state(0);
	height = $state(0);
	setRatio(ratio: Ratio) {
		this.ratio = ratio;
		if (ratio !== 'Custom') this.height = Math.round(this.width / ratios[ratio]);
	}
	get validSize() {
		return (
			!this.source?.input.frameSize ||
			[this.width, this.height].every((n) => Number.isInteger(n) && n >= 1 && n <= 16384)
		);
	}
	get resized() {
		const size = this.source?.input.frameSize;
		return Boolean(size && (this.width !== size.width || this.height !== size.height));
	}
	get dirty() {
		const source = this.source;
		return (
			this.resized || !!source?.textFields.some(({ key }) => this.fields[key] !== source.input[key])
		);
	}
	async saveSettings() {
		const source = this.source;
		if (
			!source ||
			!this.current() ||
			this.phase !== 'ready' ||
			this.savingAiPreference ||
			!this.validSize ||
			!this.dirty
		)
			return;
		const settings: Record<string, Data> = Object.create(null);
		const text: Record<string, string> = Object.create(null);
		for (const { key, path } of source.textFields) {
			if (this.fields[key] === source.input[key]) continue;
			if (source.reviewed) text[key] = this.fields[key];
			else putText(settings, path, this.fields[key]);
		}
		this.phase = 'applying';
		try {
			await operation(
				this.session,
				source.reviewed ? 'editGenerationInputs' : 'applyExtensionPatch',
				{
					media: this.media,
					guard: source.guard,
					...(source.reviewed ? { text } : { settings }),
					...(this.resized && { frameSize: { width: this.width, height: this.height } })
				}
			);
			if (this.current()) await this.load();
		} catch (e) {
			this.fail(e);
		}
	}
	result = $state.raw<Output>();
	phase = $state<
		| 'loading'
		| 'ready'
		| 'focus'
		| 'focused'
		| 'generating'
		| 'validating'
		| 'rendering'
		| 'outline'
		| 'review'
		| 'applying'
		| 'failed'
	>('loading');
	error = $state('');
	tokens = $state({ input: 0, output: 0 });
	rounds = $state(0);
	autoRepairs = $state(0);
	reviewRevisions = $state(false);
	private limit = $state(5);
	get remaining() {
		return Math.max(0, this.limit - this.rounds);
	}
	correction = $state('');
	sheet = $state('');
	reviewed = $state('');
	get canReview() {
		return !!(
			this.result?.proposal &&
			(this.result.allowImageReview === undefined || this.result.allowImageReview === true) &&
			this.sheet &&
			!this.stopped &&
			this.remaining > 0
		);
	}
	private stopped = $state(false);
	private textStalled = $state(false);
	get canRepair() {
		if (this.source?.reviewed) return this.proposalCanRepair;
		const result = this.result;
		return !!(
			result?.proposal &&
			!this.stopped &&
			!this.textStalled &&
			(result.issues.length || result.warnings.length) &&
			this.remaining > 0
		);
	}
	private patch?: ReturnType<typeof buildPatch>;
	private proposalSession?: string;
	private proposalToken?: string;
	private proposalCanRepair = $state(false);
	repairing = $state(false);
	proposalReview = $state.raw<ProposalReview>();
	outline = $state.raw<{
		summary: string;
		items: { key: string; label: string; description: string }[];
	}>();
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
		this.discardReviewed();
		this.error = e instanceof Error ? e.message : String(e);
		this.phase = 'failed';
	}
	async freeze(time?: number): Promise<Reference> {
		if (!this.current() || !this.source?.frameGuides) throw Error('Frame capture unavailable.');
		const { frame, photo } = await captureFrame(
			this.media,
			this.source.guard,
			time == null ? undefined : Math.round(time * 1e9),
			this.controller.signal
		);
		const selected = selection(
			this.session,
			frame.targets.map((t) => ({ ...t, label: t.name, values: {} }))
		);
		const ids = this.phase === 'focus' ? this.scope.targets.map((t) => t.id) : selected;
		const candidates = frame.targets
			.map((t, i) => (ids.includes(t.id) ? i : -1))
			.filter((i) => i >= 0);
		if (candidates.length === 1) frame.preferred = candidates[0];
		return {
			...sheet(photo.naturalWidth, photo.naturalHeight, photo),
			frame,
			at: Number(frame.at) / 1e9
		};
	}
	async applyFrame(frame: Frame, edit: FrameEdit, key: boolean) {
		if (
			!this.current() ||
			!this.source?.frameGuides ||
			!frame.editable ||
			this.phase !== 'ready' ||
			this.dirty
		)
			throw Error('Return to scene generation before applying a local edit.');
		if (frame.guard !== this.source.guard)
			throw Error('Capture a fresh frame to edit the updated scene.');
		await operation(this.session, 'editSpatialMotion', {
			media: this.media,
			sequence: this.source.guard.sequence!,
			at: frame.at,
			key,
			frozen: { guard: this.source.guard, source: frame.source },
			values: [{ parameter: edit.parameter, value: [...edit.value] }]
		});
		try {
			await this.load();
			const next = await this.freeze(frame.source / 1e9);
			if (!next.frame || !verifyFrame(frame, next.frame, edit))
				throw Error('Projection differs from the preview.');
			return next;
		} catch (e) {
			throw Error(
				'Edit applied. Could not verify the new frame. Check the scene or undo. ' + String(e)
			);
		}
	}
	async load() {
		try {
			this.source = await this.readSource();
			const { input, textFields, sceneBaseline } = this.source;
			if (sceneBaseline) {
				this.scene = sceneContext(sceneBaseline, await this.readRows());
				if (!this.current()) return;
			}
			this.fields = Object.fromEntries(textFields.map(({ key }) => [key, String(input[key])]));
			if (input.frameSize) {
				this.width = input.frameSize.width;
				this.height = input.frameSize.height;
				this.ratio =
					(Object.keys(ratios) as (keyof typeof ratios)[]).find(
						(key) => Math.round(this.width / ratios[key]) === this.height
					) ?? 'Custom';
			}
			this.phase = 'ready';
		} catch (e) {
			this.fail(e);
		}
	}
	async generate(visual = false, images: Reference[] = []) {
		if (this.source?.reviewed) {
			if (this.phase === 'ready') await this.generateReviewed(this.source, images);
			return;
		}
		const initial = this.phase === 'ready';
		const repeatVisual = visual && this.reviewRevisions;
		this.reviewRevisions = false;
		const budget = initial ? this.autoRepairs : repeatVisual ? this.remaining : 1;
		const start = this.rounds;
		this.correction = '';
		this.error = '';
		await this.attempt(visual, !initial && repeatVisual, initial ? images : []);
		while (
			this.current() &&
			this.phase === 'review' &&
			this.rounds - start < budget &&
			(repeatVisual ? this.canReview : initial && this.canRepair)
		) {
			await this.attempt(repeatVisual, true);
		}
		if (
			this.current() &&
			this.phase === 'review' &&
			(initial || repeatVisual) &&
			this.rounds > start
		) {
			const n = this.rounds - start;
			const outstanding = (this.result?.issues.length ?? 0) + (this.result?.warnings.length ?? 0);
			this.correction =
				(repeatVisual ? 'Visual review' : 'Automatic correction') +
				' · ' +
				n +
				(n === 1 ? ' pass' : ' passes') +
				' · ' +
				(outstanding ? outstanding + ' unresolved' : 'No reported issues');
		}
	}
	private async generateReviewed(source: Inputs, images: Reference[]) {
		if (!this.current() || this.dirty || !source.model) return;
		this.error = '';
		this.task = 'Generating proposal';
		this.started = performance.now();
		this.phase = 'generating';
		try {
			const selected = this.session.selectedNodesIds.flatMap((id) => {
				const uuid = this.session.getNodeData(id)?.uuid;
				return uuid ? [uuid] : [];
			});
			const captured = await invoke<{ session: string }>(
				proposalPlugin + 'capture_media_generation',
				{
					request: {
						media: this.media,
						guard: source.guard,
						expected: [source.provider, source.model],
						selected
					}
				}
			);
			this.proposalSession = captured.session;
			if (!this.current()) return this.discardReviewed();
			await this.runReviewed(captured.session, images);
			for (
				let attempt = 0;
				attempt < this.autoRepairs && this.current() && this.canRepair;
				attempt++
			)
				await this.repairReviewed([]);
		} catch (error) {
			if (this.current()) this.fail(error);
			else this.discardReviewed();
		}
	}

	private async runReviewed(
		session: string,
		images: Reference[],
		repair?: string,
		expand?: string
	) {
		const { metadata, reviewImages } = attachments(images);
		if (reviewImages.length) this.references = [];
		const reply = await invoke<{
			review: string;
			usage: { inputTokens: number; outputTokens: number };
			canRepair: boolean;
			outline?: Generation['outline'];
			notice?: string;
		}>(proposalPlugin + 'generate_media_proposal', {
			request: {
				media: this.media,
				session,
				repair,
				expand,
				shareImages: reviewImages.length > 0,
				images: reviewImages,
				...metadata
			}
		});
		if (!this.current()) return this.discardReviewed();
		this.tokens.input += reply.usage.inputTokens;
		this.tokens.output += reply.usage.outputTokens;
		this.proposalToken = reply.review;
		this.correction = reply.notice ?? '';
		this.outline = reply.outline;
		if (reply.outline) {
			this.proposalCanRepair = false;
			this.phase = 'outline';
			return;
		}
		this.phase = 'validating';
		const review = await requestProposal<ProposalReview>(this.media, {
			kind: 'inspect',
			review: reply.review
		});
		if (!this.current()) return this.discardReviewed();
		this.proposalReview = review;
		this.proposalCanRepair = reply.canRepair;
		this.phase = 'review';
	}

	async expandOutline() {
		if (!this.current() || this.phase !== 'outline' || !this.proposalSession || !this.proposalToken)
			return;
		this.task = 'Expanding outline';
		this.phase = 'generating';
		this.started = performance.now();
		this.error = '';
		try {
			await this.runReviewed(this.proposalSession, [], undefined, this.proposalToken);
		} catch (error) {
			if (this.current()) this.fail(error);
			else this.discardReviewed();
		}
	}

	reviseOutline() {
		if (!this.current() || this.phase !== 'outline') return;
		this.discardReviewed();
		this.correction = '';
		this.error = '';
		this.phase = 'ready';
	}

	async repairReviewed(images: Reference[]) {
		if (
			!this.current() ||
			this.phase !== 'review' ||
			!this.proposalCanRepair ||
			!this.proposalSession ||
			!this.proposalToken
		)
			return;
		this.repairing = true;
		this.task = 'Repairing proposal';
		this.started = performance.now();
		this.phase = 'generating';
		this.error = '';
		try {
			await this.runReviewed(this.proposalSession, images, this.proposalToken);
		} catch (error) {
			if (this.current()) this.fail(error);
			else this.discardReviewed();
		} finally {
			this.repairing = false;
		}
	}

	async cancelReviewedRepair() {
		if (!this.repairing || !this.proposalSession) return;
		try {
			await requestProposal(this.media, { kind: 'cancel-repair', session: this.proposalSession });
		} catch (error) {
			if (this.current() && this.repairing) this.error = String(error);
		}
	}

	private discardReviewed() {
		const session = this.proposalSession;
		this.proposalSession = undefined;
		this.proposalToken = undefined;
		this.proposalReview = undefined;
		this.outline = undefined;
		this.proposalCanRepair = false;
		if (session) void requestProposal(this.media, { kind: 'discard', session }).catch(() => {});
	}
	private async attempt(visual: boolean, automatic: boolean, images: Reference[] = []) {
		const source = this.source;
		if (!source || !this.current() || this.dirty || !['ready', 'review'].includes(this.phase))
			return;
		const previous = this.result?.proposal;
		if (
			visual
				? this.phase !== 'review' || !this.canReview
				: this.phase === 'review' && !this.canRepair
		)
			return;
		const reviewFrames = visual ? this.result?.reviewFrames : undefined;
		const { metadata, reviewImages } = attachments(images);
		if (visual) reviewImages.push(this.sheet.split(',')[1]);
		const mode = visual
			? 'Reviewing frames'
			: previous
				? 'Repairing proposal'
				: images.length
					? 'Generating with references'
					: 'Generating proposal';
		const key = JSON.stringify([source.service, source.provider, source.model, mode]);
		const history =
			timings
				.get(key)
				?.slice()
				.sort((a, b) => a - b) ?? [];
		this.estimate = history.length >= 2 ? history[Math.floor((history.length - 1) / 2)] : 0;
		this.started = performance.now();
		this.task = automatic
			? mode +
				' · ' +
				(this.rounds + 1) +
				' of ' +
				(visual ? this.limit : Math.min(this.limit, this.autoRepairs))
			: mode;
		this.progress = undefined;
		this.phase = 'generating';
		try {
			// Reject edits made while reviewing the disclosure before any data leaves the app.
			const check = await this.readSource();
			if (!this.current()) return;
			if (JSON.stringify(check) !== JSON.stringify(source))
				throw Error('The media or provider changed. Open generation again.');
			const input = { ...source.input };
			if (this.shareScene && this.scene && source.sceneBaseline) {
				const currentScene = sceneContext(source.sceneBaseline, await this.readRows());
				if (!this.current()) return;
				if (JSON.stringify(this.scene) !== JSON.stringify(currentScene))
					throw Error('The scene changed. Open generation again.');
				input.currentScene = currentScene;
			}
			if (previous) this.rounds++;
			const reply = await generateFromExtension(
				this.session,
				{
					owner: source.guard.owner,
					service: source.service,
					input: previous
						? { ...input, previous, ...(visual && { reviewFrames }) }
						: { ...input, ...metadata },
					reviewImages,
					expected: [source.provider, source.model]
				},
				this.controller.signal
			);
			if (!this.current()) return;
			remember(key, (performance.now() - this.started) / 1000);
			this.phase = 'validating';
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
			// A revision may tighten the original package limit, never extend it.
			this.limit = Math.min(
				this.limit,
				Number.isInteger(result.repairLimit) ? result.repairLimit! : 0
			);
			const stalled =
				automatic &&
				this.result &&
				result.warnings.length > 0 &&
				result.warnings.length >= this.result.warnings.length;
			if (this.patch && (result.issues.length || stalled)) {
				const message = result.issues.length
					? 'The repair failed validation. ' + result.issues[0]
					: 'The revision did not reduce the number of warnings.';
				if (visual || !automatic) throw Error(message);
				// Stop retrying with text, but keep the separate, consented visual path open.
				this.textStalled = true;
				this.error = 'Showing the previous valid proposal. ' + message;
				this.phase = 'review';
				return;
			}
			if (
				previous &&
				(result.issues.length || result.warnings.length) &&
				this.result &&
				JSON.stringify([result.issues, result.warnings]) ===
					JSON.stringify([this.result.issues, this.result.warnings])
			) {
				this.stopped = true;
				this.error = 'Checks found the same issues. Further repairs have stopped.';
			}
			if (!result.issues.length) {
				const patch = buildPatch(this.media, source.guard, result);
				await operation(this.session, 'validateExtensionPatch', patch);
				if (!this.current()) return;
				let sheet = '';
				const unchanged = visual && JSON.stringify(result.proposal) === JSON.stringify(previous);
				if (unchanged && JSON.stringify(result.reviewFrames) === JSON.stringify(reviewFrames))
					sheet = this.sheet;
				else if (result.reviewFrames?.length) {
					this.phase = 'rendering';
					sheet = await draftPreview(
						{
							media: this.media,
							guard: source.guard,
							proposal: result.proposal,
							frames: result.reviewFrames
						},
						this.controller.signal,
						(done, frame, image) => {
							if (this.current())
								this.progress = { done, frame, image, total: result.reviewFrames!.length };
						}
					);
					if (!this.current()) return;
				}
				if (visual) {
					this.textStalled = false;
					this.reviewed = unchanged
						? 'The proposal is unchanged.'
						: 'The proposal changed during review. Inspect the new frames before applying.';
					if (unchanged) this.stopped = true;
				} else this.reviewed = '';
				this.sheet = sheet;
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
			} else if (images.length && this.current() && !this.result) {
				this.error = e instanceof Error ? e.message : String(e);
				this.phase = 'ready';
			} else this.fail(e);
		}
	}
	async apply() {
		if ((!this.patch && !this.proposalToken) || !this.current() || this.phase !== 'review') return;
		if (this.proposalToken && !this.proposalReview?.canApply) return;
		this.phase = 'applying';
		try {
			if (this.proposalToken) {
				await requestProposal(this.media, { kind: 'apply', review: this.proposalToken });
				this.proposalSession = undefined;
				this.proposalToken = undefined;
			} else if (this.patch) await operation(this.session, 'applyExtensionPatch', this.patch);
			if (generation.current === this) generation.current = undefined;
		} catch (e) {
			this.fail(e);
		}
	}
	close() {
		if (this.phase === 'applying') return;
		this.controller.abort();
		this.discardReviewed();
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
