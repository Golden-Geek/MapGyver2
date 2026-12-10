<script lang="ts">
	import {
		cubeFaces,
		dot,
		oppositeFace,
		projectViewCube,
		type CubeFace,
		type View
	} from './geometry';
	import { axisColors, viewportIcons } from './viewport-icons';

	let {
		view,
		active,
		transitioning,
		disabled,
		onsnap
	}: {
		view: View;
		active: CubeFace | null;
		transitioning: boolean;
		disabled: boolean;
		onsnap: (face: CubeFace) => void;
	} = $props();

	const faces = $derived(
		projectViewCube(view).map(({ face, facing, corners, labelTransform }) => {
			const minX = Math.min(...corners.map(([x]) => x)),
				minY = Math.min(...corners.map(([, y]) => y));
			const width = Math.max(...corners.map(([x]) => x)) - minX;
			const height = Math.max(...corners.map(([, y]) => y)) - minY;
			const polygon = corners
				.map(([x, y]) => `${((x - minX) / width) * 100}% ${((y - minY) / height) * 100}%`)
				.join(', ');
			return {
				face,
				facing,
				minX,
				minY,
				width,
				height,
				polygon,
				labelTransform,
				points: corners.map((p) => p.join(',')).join(' ')
			};
		})
	);
	const neighbors = $derived.by(() => {
		if (!active || transitioning) return [];
		const sides = cubeFaces.filter((face) => face.color !== active.color);
		sides.sort((a, b) => dot(b.axis, view.basis[0]) - dot(a.axis, view.basis[0]));
		const [right, a, b, left] = sides;
		const [top, bottom] = dot(a.axis, view.basis[1]) > 0 ? [a, b] : [b, a];
		return [
			{ face: right, place: 'right', angle: -90 },
			{ face: left, place: 'left', angle: 90 },
			{ face: top, place: 'top', angle: 180 },
			{ face: bottom, place: 'bottom', angle: 0 }
		];
	});
</script>

<div class="view-cube" role="group" aria-label="View cube">
	<div class="cube">
		{#each faces as { face, facing, minX, minY, width, height, polygon, labelTransform } (face.name)}
			<button
				class="face"
				aria-label={`${face.name} orthographic view`}
				title={`${face.name} orthographic view`}
				aria-pressed={active?.name === face.name}
				style:left={`${minX}px`}
				style:top={`${minY}px`}
				style:width={`${width}px`}
				style:height={`${height}px`}
				style:clip-path={`polygon(${polygon})`}
				style:--shade={`${Math.round(11 + 31 * facing)}%`}
				{disabled}
				onclick={() => onsnap(face)}></button>
			<span
				class="face-label"
				aria-hidden="true"
				style:--label={axisColors[face.color]}
				style:transform={`matrix3d(${labelTransform.join(',')})`}>{face.name}</span>
		{/each}
		<svg class="cube-edges" aria-hidden="true" viewBox="0 0 88 88">
			{#each faces as { face, points } (face.name)}
				<polygon {points} />
			{/each}
		</svg>
		{#each neighbors as { face, place, angle } (place)}
			<button
				class={`direction ${place}`}
				aria-label={`${face.name} orthographic view`}
				title={`${face.name} orthographic view`}
				{disabled}
				onclick={() => onsnap(face)}>
				<svg aria-hidden="true" viewBox="0 0 16 16" style:rotate={`${angle}deg`}>
					<path d={viewportIcons.direction} />
				</svg>
			</button>
		{/each}
	</div>
	{#if active && !transitioning}
		{@const opposite = oppositeFace(active)}
		<button
			class="flip"
			aria-label={`${opposite.name} orthographic view`}
			title={`Flip to ${opposite.name} view`}
			{disabled}
			onclick={() => onsnap(opposite)}>
			<svg aria-hidden="true" viewBox="0 0 16 16"><path d={viewportIcons.flip} /></svg>
		</button>
	{/if}
</div>

<style>
	.view-cube {
		position: absolute;
		z-index: 1;
		top: 0.5rem;
		right: 0.55rem;
		display: grid;
		justify-items: center;
		width: 88px;
		color: #cdd8e8;
		pointer-events: none;
	}
	@container (max-width: 430px) {
		.view-cube {
			top: 3rem;
		}
	}
	.cube {
		position: relative;
		width: 88px;
		height: 88px;
		filter: drop-shadow(0 1px 3px #05091080);
	}
	.face,
	.direction,
	.flip {
		padding: 0;
		border: 0;
		color: #f0f5ff;
		pointer-events: auto;
		cursor: pointer;
	}
	.face {
		position: absolute;
		background: color-mix(in srgb, #3e424b var(--shade), #17191d);
	}
	.face[aria-pressed='true'] {
		background: #2c3038;
	}
	.face:hover,
	.face:focus-visible {
		background: #424650;
	}
	.face-label {
		position: absolute;
		inset: 0 auto auto 0;
		display: grid;
		place-items: center;
		width: 48px;
		height: 48px;
		transform-origin: 0 0;
		pointer-events: none;
		color: color-mix(in srgb, var(--label) 76%, #a3a8b2);
		font-size: 0.52rem;
		font-weight: 650;
		letter-spacing: 0.03em;
		text-transform: uppercase;
		white-space: nowrap;
	}
	button:disabled {
		cursor: default;
	}
	.cube-edges {
		position: absolute;
		inset: 0;
		width: 100%;
		pointer-events: none;
	}
	polygon {
		fill: none;
		stroke: #4c515b;
		stroke-width: 0.7;
		stroke-linejoin: round;
	}
	.direction,
	.flip {
		display: grid;
		place-items: center;
		color: #a5aab5;
		background: #21242bd9;
		border-radius: 0.25rem;
		line-height: 1;
	}
	.direction:hover,
	.direction:focus-visible,
	.flip:hover,
	.flip:focus-visible {
		background: #464c59;
	}
	.direction {
		position: absolute;
		width: 16px;
		height: 16px;
	}
	.direction svg,
	.flip svg {
		width: 11px;
		height: 11px;
		fill: currentColor;
	}
	.left {
		left: 1px;
		top: 36px;
	}
	.right {
		right: 1px;
		top: 36px;
	}
	.top {
		top: 1px;
		left: 36px;
	}
	.bottom {
		bottom: 1px;
		left: 36px;
	}
	.flip {
		width: 20px;
		height: 15px;
	}
</style>
