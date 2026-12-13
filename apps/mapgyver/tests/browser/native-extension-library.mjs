import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

const samples = [
	{ label: 'Drawing', category: 'Extensions', archive: process.env.MAPGYVER_TEST_DRAWING_PACKAGE },
	{ label: 'Slime', category: 'Simulation', archive: process.env.MAPGYVER_TEST_SLIME_PACKAGE }
];
for (const { label, archive } of samples) assert(archive, `Select the packed ${label} extension`);
const execute = promisify(execFile);
const profile = await mkdtemp(path.join(tmpdir(), 'mapgyver-extension-library-'));
const appDataDirectory = path.join(profile, 'data');
await mkdir(appDataDirectory);

// Operate only the dialog owned by this test's MapGyver process. UI Automation
// addresses the named controls directly without sending system-wide key presses.
const dialogDriver = String.raw`
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$owner = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, [int]$env:MG_EXTENSION_TEST_PID)
$name = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $env:MG_EXTENSION_TEST_TITLE)
$query = [System.Windows.Automation.AndCondition]::new($owner, $name)
$limit = [DateTime]::UtcNow.AddSeconds(6)
do {
    $dialog = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $query)
    if (!$dialog) {
        foreach ($ownedWindow in $root.FindAll([System.Windows.Automation.TreeScope]::Children, $owner)) {
            $dialog = $ownedWindow.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $query)
            if ($dialog) { break }
        }
    }
    if (!$dialog) { Start-Sleep -Milliseconds 80 }
} until ($dialog -or [DateTime]::UtcNow -gt $limit)
if (!$dialog) {
    $names = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $owner) | ForEach-Object { $_.Current.Name }
    throw "Owned extension dialog never opened. Owned windows: $names"
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ExtensionPicker {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wparam, string value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")]
    public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr dialog, uint message, IntPtr wparam, IntPtr lparam);
}
'@
if ($env:MG_EXTENSION_TEST_ARCHIVE) {
    $field = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty, '1148')
    $combo = $dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $field)
    if (!$combo) { throw 'File name control is missing' }
    $comboHandle = [IntPtr]$combo.Current.NativeWindowHandle
    $comboBox = [ExtensionPicker]::FindWindowEx($comboHandle, [IntPtr]::Zero, 'ComboBox', $null)
    if ($comboBox -eq [IntPtr]::Zero) { throw 'File name combo box is missing' }
    $edit = [ExtensionPicker]::FindWindowEx($comboBox, [IntPtr]::Zero, 'Edit', $null)
    if ($edit -eq [IntPtr]::Zero) { throw 'File name edit control is missing' }
    $null = [ExtensionPicker]::SendMessage($edit, 0x000C, [IntPtr]::Zero, [string]'')
    foreach ($character in $env:MG_EXTENSION_TEST_ARCHIVE.ToCharArray()) {
        $null = [ExtensionPicker]::SendMessage($edit, 0x0102, [IntPtr][int]$character, [IntPtr]::Zero)
    }
}
$handle = [IntPtr]$dialog.Current.NativeWindowHandle
$button = [ExtensionPicker]::GetDlgItem($handle, 1)
if ($button -eq [IntPtr]::Zero) { throw 'Accept button is missing' }
if (![ExtensionPicker]::PostMessage($handle, 0x0111, [IntPtr]1, $button)) { throw 'Could not accept the dialog' }
`;

async function acceptDialog(host, title, file = '') {
	await execute(
		'powershell.exe',
		[
			'-NoProfile',
			'-STA',
			'-EncodedCommand',
			Buffer.from(dialogDriver, 'utf16le').toString('base64')
		],
		{
			windowsHide: true,
			timeout: 10000,
			env: {
				...process.env,
				MG_EXTENSION_TEST_PID: String(host.app.pid),
				MG_EXTENSION_TEST_TITLE: title,
				MG_EXTENSION_TEST_ARCHIVE: file
			}
		}
	).catch((error) => {
		throw new Error(error.stderr || `Could not operate ${title}`);
	});
}

async function manager(page) {
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
	return page.getByRole('dialog', { name: 'Extensions', exact: true });
}

async function withEditor(check) {
	const host = await openNativeEditor({ appDataDirectory });
	try {
		await check(host);
	} catch (error) {
		const content = await host.page
			.locator('dialog')
			.allTextContents()
			.catch(() => []);
		throw new Error(`${content.join('\n')}\n${host.log()}`, { cause: error });
	} finally {
		await host.close();
	}
}

try {
	await withEditor(async (host) => {
		const library = await manager(host.page);
		await library.getByText('No extensions installed.').waitFor();
		assert(
			(await library.getByText(path.join(appDataDirectory, 'MapGyver', 'extensions')).count()) > 0
		);
		for (const { label, archive } of samples) {
			await library.getByRole('button', { name: 'Install from File…' }).click();
			await acceptDialog(host, 'Install Extension', path.resolve(archive));
			await library.getByText(label, { exact: true }).waitFor();
		}
		await library.getByText(/reopen the app/).waitFor();
	});
	await withEditor(async (host) => {
		await host.page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		const media = host.page.locator('[data-panel-id="media-manager"]');
		for (const { label, category } of samples) {
			await media.getByTitle('Create media or folder').getByRole('button').click();
			await host.page.getByRole('menuitem', { name: category, exact: true }).hover();
			await host.page.getByRole('menuitem', { name: label, exact: true }).waitFor();
			await host.page.keyboard.press('Escape');
		}
		const library = await manager(host.page);
		for (const { label } of samples) {
			await library.getByRole('button', { name: `Remove ${label}` }).click();
			await acceptDialog(host, 'Remove Extension');
			await library.getByText(label, { exact: true }).waitFor({ state: 'detached' });
		}
		await library.getByText('No extensions installed.').waitFor();
		await library.getByText(/reopen the app/).waitFor();
	});
	console.log(
		'Native extension manager installed Drawing and Slime, exposed both in Add Media after reopening, and removed them.'
	);
} finally {
	assert.equal(path.dirname(path.resolve(profile)), path.resolve(tmpdir()));
	assert(path.basename(profile).startsWith('mapgyver-extension-library-'));
	await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 });
}
