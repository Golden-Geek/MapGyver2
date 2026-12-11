// The ordinary workbench uses the generic Inspector for one project-wide precision setting.
import assert from 'node:assert/strict';
import { openNativeEditor } from './native-editor.mjs';

const app = await openNativeEditor();
try {
	await app.page.getByRole('button', { name: 'Project Settings', exact: true }).click();
	await app.page.getByText('Render Quality', { exact: true }).first().waitFor();
	await app.page.getByText('Color precision', { exact: true }).waitFor();
	assert.equal(await app.page.getByText('Color precision', { exact: true }).count(), 1);
	assert.equal(await app.page.getByText('Media color precision', { exact: true }).count(), 0);
	assert.equal(await app.page.getByText('Screen color precision', { exact: true }).count(), 0);
	console.log('Project Settings shows one shared color precision control');
} finally {
	await app.close();
}
