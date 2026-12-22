<script module lang="ts">
	import { createContext } from 'svelte';
	import type { UiNodeDto } from 'golden_ui';

	const [getVisibility, setVisibility] = createContext<{
		item: (node: UiNodeDto) => {
			name: string;
			visible: boolean | null;
			disabled: boolean;
			atMinimum: boolean;
			show: (visible: boolean) => void;
			remove: () => void;
		} | null;
		behavior: (node: UiNodeDto) => (() => void) | null;
		hasControl: (node: UiNodeDto) => boolean;
		isInactive: (node: UiNodeDto) => boolean;
		isShown: (uuid: string) => boolean;
		isOverridden: (uuid: string) => boolean;
		toggle: (uuid: string) => void;
		beginPaint: (event: PointerEvent, uuid: string) => void;
	}>();
	export { setVisibility as setGizmoRowVisibility };
</script>

<script lang="ts">
	let { node }: { node: UiNodeDto } = $props();
	const visibility = getVisibility();
	const overridden = $derived(visibility.isOverridden(node.uuid));
	const shown = $derived(!overridden && visibility.isShown(node.uuid));
	const editBehavior = $derived(visibility.behavior(node));
	const inactive = $derived(visibility.isInactive(node));
	const item = $derived(visibility.item(node));
</script>

{#if item}
	{#if item.visible !== null}
		{@const title = item.visible
			? 'Hide ' + item.name + ' from output'
			: 'Show ' + item.name + ' in output'}
		<button
			class="gizmo-visibility"
			type="button"
			aria-label={title}
			{title}
			aria-pressed={item.visible}
			disabled={item.disabled}
			onpointerdown={(e) => e.stopPropagation()}
			onclick={(e) => {
				e.stopPropagation();
				if (item) item.show(!item.visible);
			}}>
			<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor">
				<path d="M1 4q0-1 1-1h7q1 0 1 1v8q0 1-1 1H2q-1 0-1-1zM11 6l4-2v8l-4-2z" />
			</svg>
		</button>
	{/if}
	<button
		class="gizmo-visibility remove"
		type="button"
		aria-label={'Remove ' + item.name}
		title={item.atMinimum
			? 'Minimum object count reached. Add another object first.'
			: 'Remove ' + item.name}
		disabled={item.disabled || item.atMinimum}
		onpointerdown={(e) => e.stopPropagation()}
		onclick={(e) => {
			e.stopPropagation();
			item?.remove();
		}}>
		<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor">
			<path fill-rule="evenodd" d="M6 1h4l1 2h3v2H2V3h3zM3 6h10l-1 9H4zm3 1v6h1V7zm3 0v6h1V7z" />
		</svg>
	</button>
{/if}

{#if inactive}
	<span class="inactive" role="img" aria-label="Enabled but inactive" title="Enabled but inactive">
		<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor">
			<path d="M4 3h3v10H4zm5 0h3v10H9z" />
		</svg>
	</span>
{/if}

{#if editBehavior}
	<button
		class="gizmo-visibility"
		type="button"
		aria-label="Edit GLSL behavior"
		title="Edit GLSL behavior"
		onclick={editBehavior}>
		<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor">
			<path
				d="M5 3 0 8l5 5 1.4-1.4L2.8 8l3.6-3.6zm6 0-1.4 1.4L13.2 8l-3.6 3.6L11 13l5-5zM8.5 2h2l-3 12h-2z" />
		</svg>
	</button>
{/if}
{#if visibility.hasControl(node)}
	<button
		type="button"
		class="gizmo-visibility"
		data-particle-gizmo-visibility={node.uuid}
		aria-label={`Gizmo visibility for ${node.meta.label}`}
		aria-pressed={shown}
		disabled={overridden}
		title={overridden
			? `Gizmos for ${node.meta.label} are hidden by the toolbar filters`
			: `${shown ? 'Hide' : 'Show'} gizmos for ${node.meta.label}`}
		onpointerdown={(event) => visibility.beginPaint(event, node.uuid)}
		onclick={(event) => {
			// Pointer presses already toggled on down. Keyboard and assistive clicks have no count.
			if (event.detail === 0) visibility.toggle(node.uuid);
		}}>
		<svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor" fill-rule="evenodd">
			{#if shown}
				<path
					d="M.6 8S3.3 3.6 8 3.6 15.4 8 15.4 8 12.7 12.4 8 12.4.6 8 .6 8ZM8 5.3a2.7 2.7 0 1 0 0 5.4 2.7 2.7 0 0 0 0-5.4Z" />
				<circle cx="8" cy="8" r="1.4" />
			{:else}
				<path
					d="M.6 8s1.45-2.45 4.11-3.68L2.43 2.04 3.72.75l11.53 11.53-1.29 1.29-2.14-2.14c-1.04.58-2.32.97-3.82.97C3.3 12.4.6 8 .6 8Zm4.76-.58a2.7 2.7 0 0 0 3.22 3.22L5.36 7.42ZM8 3.6c4.7 0 7.4 4.4 7.4 4.4s-.55.9-1.6 1.9L7.53 3.62 8 3.6Z" />
			{/if}
		</svg>
	</button>
{/if}

<style>
	.gizmo-visibility.remove {
		color: var(--gc-color-text);
	}
	.gizmo-visibility.remove:disabled {
		opacity: 0.35;
	}
	.gizmo-visibility.remove:not(:disabled):hover {
		color: #ff8585;
	}
	.inactive {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.25rem;
		height: 1.4rem;
		color: color-mix(in srgb, var(--gc-color-text) 68%, transparent);
	}
	.gizmo-visibility {
		display: grid;
		place-items: center;
		width: 1.45rem;
		height: 1.4rem;
		border: 0;
		border-radius: 0.25rem;
		padding: 0;
		background: transparent;
		color: color-mix(in srgb, var(--gc-color-selection) 72%, var(--gc-color-text));
		cursor: pointer;
		touch-action: none;
	}
	.gizmo-visibility[aria-pressed='false']:not(:disabled) {
		color: color-mix(in srgb, var(--gc-color-text) 46%, transparent);
		filter: grayscale(1);
	}
	.gizmo-visibility:disabled {
		color: #8dbaff;
		cursor: not-allowed;
	}
	.gizmo-visibility:not(:disabled):hover,
	.gizmo-visibility:focus-visible {
		background: color-mix(in srgb, var(--gc-color-text) 12%, transparent);
	}
	svg {
		width: 1rem;
		height: 1rem;
	}
</style>
