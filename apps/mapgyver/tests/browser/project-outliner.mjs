/** Open Golden's project Outliner for nodes intentionally absent from the Medias panel. */
export async function openProjectOutliner(page) {
	const group = page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
	await group.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	const outliner = page.locator('.outliner-panel:visible');
	await outliner.getByRole('tree', { name: 'Project tree' }).waitFor();
	return async (label) => {
		await outliner.getByPlaceholder('Search...').fill(label);
		return outliner.getByRole('button', { name: label, exact: true });
	};
}
