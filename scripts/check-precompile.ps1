# Run the actual portable cores in a disposable Windows runner. With no
# history, the offline command must return before creating a D3D12 device.
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or -not $env:RUNNER_TEMP) { throw 'Requires a disposable Windows runner' }
$portable = (Resolve-Path -LiteralPath (Join-Path $env:RUNNER_TEMP 'portable')).Path
$cores = @(
    @{ Name = 'vodka'; Prefix = 'LARP'; Exe = 'vodka.exe' },
    @{ Name = 'larp'; Prefix = 'LARP'; Exe = 'bin/larp.exe' },
    @{ Name = 'larp'; Prefix = 'LARP'; Exe = 'bin/larp-amd.exe' },
    @{ Name = 'kovak'; Prefix = 'KOVAK'; Exe = 'kovak.exe' }
)

function Test-OfflineCommand([hashtable]$core, [string]$folder, [switch]$HelpOnly) {
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.WorkingDirectory = Join-Path $portable "cores/$($core.Name)"
    $start.FileName = Join-Path $start.WorkingDirectory $core.Exe
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $shaders = Join-Path (Split-Path -Parent $start.FileName) 'shader-replace'
    if (-not (Test-Path -LiteralPath $start.FileName -PathType Leaf) -or
        -not (Test-Path -LiteralPath $shaders -PathType Container)) {
        throw "Missing runtime or shader pack for $($core.Exe)"
    }
    foreach ($key in @($start.Environment.Keys)) {
        if ($key -match '^(LARP|VODKA|KOVAK|UNIFIED)_') { [void]$start.Environment.Remove($key) }
    }
    $prefix = $core.Prefix
    $start.Environment["${prefix}_CACHE_DIR"] = Join-Path $folder 'cache'
    $start.Environment["${prefix}_GAME_DIR"] = Join-Path $folder 'game'
    $start.Environment["${prefix}_DATA_DIR"] = Join-Path $folder 'data'
    $start.Environment["${prefix}_SHADER_REPLACE"] = $shaders
    $start.Environment['NO_COLOR'] = '1'
    if ($HelpOnly) {
        $start.ArgumentList.Add('prepare-shaders')
        $start.ArgumentList.Add('--help')
        $expected = '--prepare-mode'
    } else {
        $start.ArgumentList.Add('dayline-pipelines')
        if ($core.Name -eq 'vodka') {
            $start.ArgumentList.Add('--console')
            $start.ArgumentList.Add('series-s')
        }
        $expected = '(?m)^DAYLINE_NO_HISTORY\r?$'
    }
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(20000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
            throw "Offline command timed out for $($core.Exe)"
        }
        if (-not $stdout.Wait(2000) -or -not $stderr.Wait(2000)) {
            throw "Offline command output timed out for $($core.Exe)"
        }
        if ($HelpOnly -and $core.Name -eq 'vodka' -and $stdout.Result -cnotmatch '--console') {
            throw 'VODKA prepare-shaders must accept the same console as the game'
        }
        if ($process.ExitCode -ne 0 -or $stdout.Result -cnotmatch $expected) {
            throw "$($core.Exe) $($start.ArgumentList[0]) failed ($($process.ExitCode)) $($stdout.Result) $($stderr.Result)"
        }
    } finally {
        $process.Dispose()
    }
}

$work = Join-Path $env:RUNNER_TEMP "Dayline 预编译 $([guid]::NewGuid())"
New-Item -ItemType Directory -Path $work | Out-Null
try {
    foreach ($core in $cores) {
        $folder = Join-Path $work ([IO.Path]::GetFileNameWithoutExtension($core.Exe))
        foreach ($dir in 'cache', 'game', 'data') {
            [void][IO.Directory]::CreateDirectory((Join-Path $folder $dir))
        }
        Test-OfflineCommand -core $core -folder $folder -HelpOnly
        Test-OfflineCommand -core $core -folder $folder
        if (-not (Test-Path -LiteralPath (Join-Path $folder 'cache/shaders') -PathType Container)) {
            throw "$($core.Exe) did not use the requested cache"
        }
        foreach ($dir in 'game', 'data') {
            if (Get-ChildItem -LiteralPath (Join-Path $folder $dir) -Force) {
                throw "$($core.Exe) changed $dir during offline preparation"
            }
        }
        Write-Output "$($core.Exe) passed offline command and empty-history checks."
    }
    $darner = Join-Path $portable 'cores/darner/darner.exe'
    if (-not (Test-Path -LiteralPath $darner -PathType Leaf)) { throw 'Missing prebuilt darner.exe' }
    $dfolder = Join-Path $work 'darner'
    foreach ($dir in 'cache', 'game', 'data') {
        [void][IO.Directory]::CreateDirectory((Join-Path $dfolder $dir))
    }
    $dstart = [System.Diagnostics.ProcessStartInfo]::new()
    $dstart.WorkingDirectory = Split-Path -Parent $darner
    $dstart.FileName = $darner
    $dstart.UseShellExecute = $false
    $dstart.CreateNoWindow = $true
    $dstart.RedirectStandardOutput = $true
    $dstart.RedirectStandardError = $true
    foreach ($key in @($dstart.Environment.Keys)) {
        if ($key -match '^(LARP|VODKA|KOVAK|DARNER|UNIFIED)_') { [void]$dstart.Environment.Remove($key) }
    }
    $dstart.Environment['DARNER_HOME'] = $dfolder
    $dstart.Environment['DARNER_CACHE_DIR'] = Join-Path $dfolder 'cache'
    $dstart.Environment['DARNER_GAME_DIR'] = Join-Path $dfolder 'game'
    $dstart.Environment['DARNER_DATA_DIR'] = Join-Path $dfolder 'data'
    $dstart.Environment['NO_COLOR'] = '1'
    $dstart.ArgumentList.Add('--lang')
    $dstart.ArgumentList.Add('zh-CN')
    $dstart.ArgumentList.Add('config')
    $dp = [System.Diagnostics.Process]::Start($dstart)
    try {
        $dout = $dp.StandardOutput.ReadToEndAsync()
        $derr = $dp.StandardError.ReadToEndAsync()
        if (-not $dp.WaitForExit(20000)) {
            $dp.Kill($true)
            [void]$dp.WaitForExit(5000)
            throw 'darner.exe config timed out'
        }
        if (-not $dout.Wait(2000) -or -not $derr.Wait(2000)) { throw 'darner.exe config output timed out' }
        if ($dp.ExitCode -ne 0 -or $dout.Result -notmatch 'data_dir') {
            throw "darner.exe config failed ($($dp.ExitCode)) $($dout.Result) $($derr.Result)"
        }
        foreach ($dir in 'game', 'data') {
            if (Get-ChildItem -LiteralPath (Join-Path $dfolder $dir) -Force) {
                throw "darner.exe config changed $dir"
            }
        }
        Write-Output 'darner.exe passed config check.'
    } finally {
        $dp.Dispose()
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
