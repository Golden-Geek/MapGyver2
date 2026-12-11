<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { UiNodeDto } from 'golden_ui';
	import MediaInspector from './media/MediaInspector.svelte';
	import ScreenInspector from './screens/ScreenInspector.svelte';
	import ApplicationInspector from './applications/ApplicationInspector.svelte';
	import type { NodeInspectorChildFilter } from 'golden_ui';
	let {
		node,
		level,
		defaultHeader,
		defaultContent,
		defaultChildren,
		collapsed = false
	}: {
		node: UiNodeDto;
		level: number;
		defaultHeader?: Snippet<[Snippet?, Snippet?]>;
		defaultContent?: Snippet<[Snippet?]>;
		defaultChildren?: Snippet<[String?, NodeInspectorChildFilter?]>;
		collapsed?: boolean;
	} = $props();
</script>

{#if node.node_type === 'mapgyver.screen' || node.node_type === 'mapgyver.surface'}<ScreenInspector
		{node}
		{defaultHeader}
		{defaultContent}
		{defaultChildren} />
{:else if node.node_type === 'mapgyver.app_control'}<ApplicationInspector
		{node}
		{defaultHeader}
		{defaultContent}
		{defaultChildren} />
{:else}<MediaInspector
		{node}
		{level}
		{collapsed}
		{defaultHeader}
		{defaultContent}
		{defaultChildren} />{/if}
