<script lang="ts">
	import Tree from './OscQueryTree.svelte';
	import type { OscQueryFolder } from './oscquery';

	let { folder }: { folder: OscQueryFolder } = $props();
</script>

<ul>
	{#each folder.folders as child (child.name)}
		<li>
			<details open>
				<summary>{child.name}</summary>
				<Tree folder={child} />
			</details>
		</li>
	{/each}
	{#each folder.parameters as parameter (parameter.path)}
		<li class="parameter" title={parameter.description ?? parameter.path}>
			<code>{parameter.path.split('/').at(-1)}</code>
			<span>
				{parameter.trigger ? 'Trigger' : (parameter.type_tag ?? 'Unknown type')}
				{#if !parameter.writable}
					· Read only
				{:else if !parameter.supported}
					· Unsupported
				{:else if !parameter.readable}
					· Write only
				{/if}
				{#if parameter.automatic}
					· Automatic{/if}
			</span>
		</li>
	{/each}
</ul>

<style>
	ul {
		list-style: none;
		margin: 0;
		padding-inline-start: 0.7rem;
	}

	summary {
		cursor: pointer;
	}

	.parameter {
		display: flex;
		justify-content: space-between;
		gap: 0.5rem;
		padding-block: 0.15rem;
	}

	.parameter code {
		overflow-wrap: anywhere;
	}

	.parameter span {
		flex: none;
		opacity: 0.7;
	}
</style>
