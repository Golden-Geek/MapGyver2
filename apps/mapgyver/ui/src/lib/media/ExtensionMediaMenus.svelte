<script lang="ts">
	import { appState, HeaderMenu } from 'golden_ui';
	import { extensionMediaMenus, extensionMenuTarget } from './extension-editors.svelte';
	import { invokeMediaEdit } from './operations';

	const session = $derived(appState.session);
	const menus = $derived(
		session
			? extensionMediaMenus(session).map(({ extension_type, menu }) => ({
					id: extension_type,
					label: menu.label,
					items: menu.items.map(({ label, action }, item) => {
						const target = () => extensionMenuTarget(session, extension_type, action.collection);
						return {
							label,
							disabled: !target(),
							action: () => {
								const media = target();
								if (media)
									void invokeMediaEdit(session, {
										kind: 'RunExtensionMenuItem',
										media,
										item
									}).catch(() => {});
							}
						};
					})
				}))
			: []
	);
</script>

{#each menus as menu (menu.id)}
	<HeaderMenu label={menu.label} items={menu.items} />
{/each}
