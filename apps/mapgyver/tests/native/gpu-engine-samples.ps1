param(
    [Parameter(Mandatory = $true)][string]$AdapterKey
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

if ($AdapterKey -notmatch '^dxgi:([0-9a-f]{8}):([0-9a-f]{8})$') {
    throw 'Expected a DXGI adapter key'
}
$adapterLuid = "luid_0x$($Matches[1])_0x$($Matches[2])"
$names = @{}

# Preserve the individual WDDM engine numbers. Usage percentages from
# different engines do not constitute a device-wide utilization percentage.
Get-Counter -Counter '\GPU Engine(*)\Utilization Percentage' -SampleInterval 1 -Continuous -ErrorAction SilentlyContinue |
    ForEach-Object {
        $when = [DateTimeOffset]::Now
        $qpc = [Diagnostics.Stopwatch]::GetTimestamp()
        $engines = foreach ($sample in $_.CounterSamples) {
            if ($sample.Status -gt 1 -or $sample.CookedValue -le 0) { continue }
            if ($sample.InstanceName -notmatch "^pid_(\d+)_${adapterLuid}_phys_(\d+)_eng_(\d+)_engtype_([^#]+)") { continue }
            $ownerPid = [int]$Matches[1]
            $physical = [int]$Matches[2]
            $engine = [int]$Matches[3]
            $engineType = $Matches[4]
            if (!$names.ContainsKey($ownerPid)) {
                $owner = Get-Process -Id $ownerPid -ErrorAction SilentlyContinue
                $names[$ownerPid] = if ($owner) { $owner.ProcessName } else { $null }
            }
            @{
                pid = $ownerPid
                name = $names[$ownerPid]
                physical = $physical
                engine = $engine
                engineType = $engineType
                utilization = $sample.CookedValue
            }
        }
        @{
            localTime = $when.ToString('o')
            qpc = $qpc.ToString()
            qpcFrequency = [Diagnostics.Stopwatch]::Frequency
            engines = @($engines)
        } | ConvertTo-Json -Depth 3 -Compress
    }
