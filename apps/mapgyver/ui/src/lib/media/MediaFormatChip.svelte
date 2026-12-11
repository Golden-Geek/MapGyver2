<script lang="ts">
	let { label, title }: { label: string; title: string } = $props();
</script>

<span class="format-hint" {title}>{label}</span>

<style>
	.format-hint {
		align-self: center;
		flex: none;
		margin-inline: 0.35rem;
		padding: 0.12rem 0.48rem;
		border: 1px solid color-mix(in srgb, currentColor 32%, transparent);
		border-radius: 999px;
		background: color-mix(in srgb, currentColor 11%, transparent);
		color: var(--gc-focus-color, #a3bfff);
		font-size: 0.65rem;
		font-weight: 650;
		letter-spacing: 0.035em;
		line-height: 1.15;
		white-space: nowrap;
	}
</style>
