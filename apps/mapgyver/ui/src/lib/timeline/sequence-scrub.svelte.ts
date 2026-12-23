import { SvelteMap } from 'svelte/reactivity';
import type { UiNodeDto, WorkbenchSession } from 'golden_ui';

type SeekPhase = 'drag' | 'commit' | 'cancel';
type Seek = {
	phase: SeekPhase;
	value: number;
	report: (message: string) => void;
};

class SequenceScrub {
	position = $state<number>();
	owner: symbol | undefined;
	private queue: Seek[] = [];
	private frame = 0;
	private sending = false;
	private latest?: Seek;
	readonly generation: number;

	constructor(
		private host: WorkbenchSession,
		private uuid: string,
		private forget: () => void
	) {
		this.generation = host.snapshotGeneration;
	}

	add(seek: Seek) {
		this.latest = seek;
		this.position = seek.phase === 'cancel' ? undefined : seek.value;
		// Keep the newest preview between consecutive release/cancel commands.
		if (this.queue.at(-1)?.phase === 'drag') this.queue.pop();
		this.queue.push(seek);
		if (seek.phase !== 'drag' && this.frame) {
			cancelAnimationFrame(this.frame);
			this.frame = 0;
		}
		this.schedule();
	}

	private schedule() {
		if (this.sending || this.frame || !this.queue.length) return;
		if (this.queue[0].phase === 'drag') {
			this.frame = requestAnimationFrame(() => {
				this.frame = 0;
				void this.send();
			});
		} else void this.send();
	}

	private async send() {
		const seek = this.queue.shift()!;
		const sequence =
			this.host.snapshotGeneration === this.generation &&
			this.host.graph.state.nodesById.getByUuid(this.uuid);
		if (!sequence) {
			this.forget();
			this.queue = [];
			return;
		}
		const key =
			seek.phase === 'drag'
				? 'preview_position_ms'
				: seek.phase === 'commit'
					? 'position_ms'
					: 'cancel_preview';
		this.sending = true;
		try {
			const param = sequence.children
				.map((id) => this.host.getNodeData(id))
				.find((node) => node?.decl_id === key);
			if (!param) throw Error('Missing timeline parameter ' + key);
			await this.host.sendIntent({
				kind: 'setParam',
				node: param.node_id,
				value: seek.phase === 'cancel' ? { kind: 'trigger' } : { kind: 'float', value: seek.value },
				behaviour: 'Append'
			});
			seek.report('');
		} catch (error) {
			seek.report(String(error));
		} finally {
			this.sending = false;
			if (this.latest === seek && seek.phase !== 'drag') this.forget();
			this.schedule();
		}
	}
}

const scrubs = new WeakMap<WorkbenchSession, SvelteMap<string, SequenceScrub>>();

function activeScrubs(session: WorkbenchSession) {
	let map = scrubs.get(session);
	if (!map) scrubs.set(session, (map = new SvelteMap()));
	return map;
}

/** Both editors display the newest pointer position while Golden applies the seek. */
export function sequenceScrub(
	host: () => WorkbenchSession,
	target: () => UiNodeDto | undefined,
	report: (message: string) => void
) {
	const owner = Symbol();
	let drag: SequenceScrub | undefined;
	return {
		get dragging() {
			return drag?.owner === owner && drag.generation === host().snapshotGeneration;
		},
		get position() {
			const session = host();
			const current = activeScrubs(session).get(target()?.uuid ?? '');
			return current?.generation === session.snapshotGeneration ? current.position : undefined;
		},
		seek(value: number, phase: SeekPhase) {
			if (phase === 'cancel') {
				if (drag?.owner === owner) {
					drag.owner = undefined;
					drag.add({ phase, value, report });
				}
				drag = undefined;
				return;
			}
			const session = host();
			const uuid = target()?.uuid;
			if (!uuid) return;
			const bySequence = activeScrubs(session);
			let current = bySequence.get(uuid);
			if (current?.generation !== session.snapshotGeneration) current = undefined;
			if (drag && drag !== current) {
				if (phase === 'commit') drag = undefined;
				return;
			}
			if (!current) {
				const state = new SequenceScrub(session, uuid, () => {
					if (bySequence.get(uuid) === state) bySequence.delete(uuid);
				});
				bySequence.set(uuid, state);
				current = state;
			}
			if (current.owner && current.owner !== owner) return;
			drag = phase === 'drag' ? current : undefined;
			current.owner = drag ? owner : undefined;
			current.add({ phase, value, report });
		}
	};
}
