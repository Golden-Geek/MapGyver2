/** Exercise the ordinary node menu from the editor, including selected transform handles. */
export async function compositionNodeMenuAction(page, panel, action, submenu = null) {
	await panel.and(page.locator('[data-composition-busy="false"]')).waitFor();
	await page.locator('.gc-node-context-menu').waitFor({ state: 'hidden' });
	const handle = panel.locator('[data-instance-handle="Translate"][aria-disabled="false"]');
	await handle.waitFor();
	await handle.evaluate((element) =>
		element.dispatchEvent(
			new MouseEvent('contextmenu', { bubbles: true, clientX: 500, clientY: 350 })
		)
	);
	const item = (label) =>
		page.getByRole('menuitem').filter({
			has: page.locator('.gc-context-item-label').filter({
				hasText: new RegExp(`^${RegExp.escape(label)}$`)
			})
		});
	if (submenu) await item(submenu).hover();
	await item(action).click();
}
