param(
    [Parameter(Mandatory = $true)][int]$ProcessId,
    [Parameter(Mandatory = $true)][string]$Controls,
    [switch]$Button,
    [switch]$PreviewBounds
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$owner = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::ProcessIdProperty,
    $ProcessId
)

function Find-Control([string]$name, [switch]$Bounds) {
    $deadline = (Get-Date).AddSeconds(12)
    $found = $false
    $controls = @()
    do {
        $root = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
            [System.Windows.Automation.TreeScope]::Children, $owner
        ) | Where-Object {
            $_.Current.ClassName -ne 'GoldenNativeOutputWindow' -and
            $_.Current.Name.StartsWith('MapGyver 2', [StringComparison]::Ordinal)
        } | Select-Object -First 1
        if ($root) {
            $property = [System.Windows.Automation.AutomationElement]::NameProperty
            $condition = [System.Windows.Automation.OrCondition]::new(
                [System.Windows.Automation.PropertyCondition]::new($property, $name),
                [System.Windows.Automation.PropertyCondition]::new($property, "$name Close panel")
            )
            $controls = @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition))
            if ($name -in @('Medias', 'Media Preview')) {
                $tabs = [System.Windows.Automation.PropertyCondition]::new(
                    [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::TabItem
                )
                $controls += @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $tabs) |
                    Where-Object { $_.Current.Name.StartsWith("$name ", [StringComparison]::Ordinal) })
            }
            foreach ($control in $controls) {
                try {
                    if ($Button -and $control.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) { continue }
                    if ($Bounds) {
                        $rect = $control.Current.BoundingRectangle
                        if (!$control.Current.IsOffscreen -and $rect.Width -gt 40 -and $rect.Height -gt 40) {
                            return @{ left = $rect.Left; top = $rect.Top; width = $rect.Width; height = $rect.Height }
                        }
                        continue
                    }
                    if (!$control.Current.IsEnabled) { continue }
                    $pattern = $null
                    if ($control.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
                        $pattern.Invoke()
                        $found = $true
                        break
                    }
                    if ($control.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pattern)) {
                        $pattern.Select()
                        $found = $true
                        break
                    }
                } catch [System.Windows.Automation.ElementNotAvailableException] {
                    continue
                }
            }
        }
        if (!$found) { Start-Sleep -Milliseconds 100 }
    } while (!$found -and (Get-Date) -lt $deadline)
    if (!$found) {
        if (!$root) { throw "Cannot find the MapGyver editor window in process $ProcessId" }
        $available = $root.FindAll(
            [System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition
        ) | Where-Object { $_.Current.Name -match 'Preview|Editor|Media' } |
            Select-Object -First 30 | ForEach-Object {
                "$($_.Current.Name) [$($_.Current.ControlType.ProgrammaticName), offscreen=$($_.Current.IsOffscreen)]"
            }
        throw "Cannot open '$name' in MapGyver process $ProcessId. Visible controls $($available -join ', ')"
    }
}

if ($PreviewBounds) {
    Find-Control $Controls -Bounds | ConvertTo-Json -Compress
} else {
    foreach ($control in ($Controls -split '\|')) { Find-Control $control }
}
