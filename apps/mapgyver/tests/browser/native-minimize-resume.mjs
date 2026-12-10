// Real Windows minimize/restore in an isolated workbench, with no global key injection.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-minimize-resume-'));
const native = await openNativeEditor();
const { app, page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
const python = (args) =>
	execFileSync('python', args, { windowsHide: true, encoding: 'utf8', timeout: 5000 });
const mainWindow = () => {
	const windows = JSON.parse(
		python(['apps/mapgyver/tests/native_output/window_state.py', String(app.pid), '--main'])
	);
	assert.equal(windows.length, 1, JSON.stringify(windows));
	return windows[0];
};
const nativeWindowCommand = (hwnd, action) =>
	python([
		'-c',
		`import ctypes as c, sys
from ctypes import wintypes as w
hwnd, pid = map(int, sys.argv[1:3])
user = c.WinDLL('user32', use_last_error=True)
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
owner = w.DWORD()
assert user.GetWindowThreadProcessId(hwnd, c.byref(owner)) and owner.value == pid
if sys.argv[3] == 'restore':
    user.ShowWindowAsync.argtypes = [w.HWND, c.c_int]
    assert user.ShowWindowAsync(hwnd, 4), c.get_last_error() # SW_SHOWNOACTIVATE
else:
    user.SendMessageTimeoutW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(c.c_size_t)]
    user.SendMessageTimeoutW.restype = w.LPARAM
    result = c.c_size_t()
    assert user.SendMessageTimeoutW(hwnd, 0, 0, 0, 3, 1000, c.byref(result)), 'Editor message pump is hung'`,
		String(hwnd),
		String(app.pid),
		action
	]);

let token, report;
async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function edit(payload) {
	const result = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(result.success, JSON.stringify(result));
	return result.result.value;
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'SolidColor' });
	const observer = await createPreviewOutputObserver(post, directory, page);
	await observer.demand(reference);
	const sample = async (label, rgb) => {
		await edit({
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'SolidColor', rgba: [...rgb, 1] }
		});
		await observer.observePixels(label, [...rgb.map((value) => value * 255), 255]);
	};
	await sample('before', [1, 0, 0]);
	const { hwnd } = mainWindow();
	async function waitState(minimized) {
		const deadline = Date.now() + 5000;
		for (;;) {
			const state = mainWindow();
			assert.equal(state.hwnd, hwnd, 'The same native window must survive restore');
			if (state.visible && state.minimized === minimized) return;
			assert(Date.now() < deadline, JSON.stringify({ minimized, state }));
			await delay(60);
		}
	}
	const minimize = page.getByRole('button', { name: 'Minimize app', exact: true });
	await minimize.click();
	await waitState(true);
	await sample('minimized', [0, 1, 0]);
	await waitState(true);
	nativeWindowCommand(hwnd, 'restore');
	await waitState(false);
	nativeWindowCommand(hwnd, 'ping');
	await sample('restored', [0, 0, 1]);
	// A second titlebar click proves normal WebView-to-host input after the restore.
	await minimize.click();
	await waitState(true);
	nativeWindowCommand(hwnd, 'restore');
	await waitState(false);
	nativeWindowCommand(hwnd, 'ping');
	assert.deepEqual(errors, []);
	report = { result: 'pass', hwnd, directory, pixels: observer.observations };
} finally {
	await native.close();
}
await writeFile(path.join(directory, 'resume.json'), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report));
