<script lang="ts">
	import { minThumbnailSize, maxThumbnailSize, useThumbnailSize } from './thumbnail-size.svelte';
	const setting = useThumbnailSize();
</script>

<label>
	<span>Thumbnail size</span>
	<input
		type="range"
		min={minThumbnailSize}
		max={maxThumbnailSize}
		step="8"
		value={setting.size}
		oninput={(event) => (setting.size = event.currentTarget.valueAsNumber)} />
</label>

<style>
	label {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0.2rem 0.45rem;
		font-size: 0.75rem;
	}
	span {
		white-space: nowrap;
	}
	input {
		min-width: 0;
		width: min(8rem, 55%);
		accent-color: var(--gc-color-selection);
	}
</style>
