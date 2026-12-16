param(
    [Parameter(Mandatory = $true)][int]$ProcessId,
    [Parameter(Mandatory = $true)][string]$Title,
    [string]$Folder,
    [string]$FilePath
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class ExtensionPathPicker
{
    [DllImport("user32.dll")]
    public static extern bool IsChild(IntPtr parent, IntPtr child);

    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)]
    public static extern IntPtr SetText(IntPtr window, uint message, UIntPtr unused, string text,
        uint flags, uint timeout, out UIntPtr result);

    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    public static extern bool PostMessage(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);
}
'@
$element = [System.Windows.Automation.AutomationElement]
$owner = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $ProcessId)
$name = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $Title)
$root = $element::RootElement
$children = [System.Windows.Automation.TreeScope]::Children
$descendants = [System.Windows.Automation.TreeScope]::Descendants
$deadline = (Get-Date).AddSeconds(15)

do {
    foreach ($window in $root.FindAll($children, $owner)) {
        $dialog = if ($window.Current.Name -ceq $Title) { $window } else { $window.FindFirst($descendants, $name) }
        if ($dialog) { break }
    }
    if (!$dialog) { Start-Sleep -Milliseconds 100 }
} while (!$dialog -and (Get-Date) -lt $deadline)
if (!$dialog) { throw "Cannot find '$Title' in MapGyver process $ProcessId." }

$controls = $dialog.FindAll($descendants, [System.Windows.Automation.Condition]::TrueCondition)
$selectedPath = if ($FilePath) { $FilePath } else { $Folder }
$buttonId = if ($selectedPath) { '1' } else { '2' }
$button = $controls | Where-Object {
    $_.Current.AutomationId -eq $buttonId -and $_.Current.NativeWindowHandle
} | Select-Object -First 1
$inputField = $controls | Where-Object {
    $_.Current.NativeWindowHandle -and (
        ($FilePath -and $_.Current.ClassName -eq 'Edit' -and $_.Current.AutomationId -in @('1001', '1148')) -or
        ($Folder -and $_.Current.AutomationId -eq '1152')
    )
} | Select-Object -First 1

if (!$button -or ($selectedPath -and !$inputField)) {
    $available = $controls | Select-Object -First 60 | ForEach-Object {
        "$($_.Current.Name) [$($_.Current.AutomationId), $($_.Current.ClassName), $($_.Current.ControlType.ProgrammaticName)]"
    }
    throw "Cannot operate '$Title'. Available controls $($available -join ', ')"
}
$dialogHandle = [IntPtr]$dialog.Current.NativeWindowHandle
$buttonHandle = [IntPtr]$button.Current.NativeWindowHandle
# The common dialog may expose its edit and buttons as raw panes without UI Automation patterns.
if (![ExtensionPathPicker]::IsChild($dialogHandle, $buttonHandle)) {
    throw "The picker button is outside the owned dialog."
}
if ($selectedPath) {
    $inputHandle = [IntPtr]$inputField.Current.NativeWindowHandle
    if (![ExtensionPathPicker]::IsChild($dialogHandle, $inputHandle)) {
        throw "The picker input is outside the owned dialog."
    }
    $result = [UIntPtr]::Zero
    $setTextMessage = 0x000C # WM_SETTEXT
    $abortIfHung = 2 # SMTO_ABORTIFHUNG
    $received = [ExtensionPathPicker]::SetText(
        $inputHandle, $setTextMessage, [UIntPtr]::Zero, $selectedPath, $abortIfHung, 2000, [ref]$result
    )
    if ($received -eq [IntPtr]::Zero -or $result -eq [UIntPtr]::Zero) {
        throw "Cannot set the picker input."
    }
}
$clickMessage = 0x00F5 # BM_CLICK
if (![ExtensionPathPicker]::PostMessage($buttonHandle, $clickMessage, [UIntPtr]::Zero, [IntPtr]::Zero)) {
    throw "Cannot click the picker button."
}
