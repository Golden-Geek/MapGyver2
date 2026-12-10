<script lang="ts">
	import warningIcon from 'golden_ui/style/icons/warning.svg';
	let { message, warning = false }: { message: string; warning?: boolean } = $props();
</script>

<div class="message" class:warning role={warning ? 'alert' : 'status'}>
	<span>
		{#if warning}<img src={warningIcon} alt="" />{/if}
		{message}
	</span>
</div>

<style>
	.message {
		position: absolute;
		inset: auto 0.5rem 0.5rem;
		display: flex;
		justify-content: center;
		pointer-events: none;
	}
	span {
		padding: 0.25em 0.55em;
		border-radius: 0.25em;
		background: #161616e8;
		color: #fff;
		font-size: 0.85em;
		overflow-wrap: anywhere;
	}
	.warning span {
		border: 1px solid var(--gc-color-warning, #e4901c);
	}
	img {
		width: 1em;
		height: 1em;
		margin-right: 0.25em;
		vertical-align: -0.12em;
	}
</style>
