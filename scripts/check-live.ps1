# Exercise the actual updater in a disposable, empty Windows CI profile.
param([Parameter(Mandatory=$true)][string] $Directory)
$ErrorActionPreference = 'Stop'
$dir = (Resolve-Path $Directory).Path
$tag = 'v' + (Get-Content -Raw package.json | ConvertFrom-Json).version
$root = Join-Path $env:LOCALAPPDATA 'Programs\Dayline'
$data = Join-Path $env:LOCALAPPDATA 'Dayline'
$portable = Join-Path $env:RUNNER_TEMP 'dayline-live-portable'
$index = Join-Path $env:RUNNER_TEMP 'dayline-live-index.json'
if ((Test-Path $root) -or (Test-Path $data) -or (Test-Path $portable)) { throw 'Clean runner required' }
curl.exe --fail --retry 3 --max-time 40 -o $index 'https://codex-reset.opentunnel.asia/dayline-updates/index.json'
if ($LASTEXITCODE -ne 0) { throw 'Public index unavailable' }
$meta = (Get-Content $index -Raw | ConvertFrom-Json).payload | ConvertFrom-Json
if ($meta.releases[0].tag -ne $tag) { throw 'Unexpected live version' }
[IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $dir 'Dayline-Win64.zip'),$portable)
$installer = Start-Process -FilePath (Join-Path $dir 'Dayline-Setup.exe') -ArgumentList '/S' -Wait -PassThru
if ($installer.ExitCode -ne 0) { throw 'Initial install failed' }
$save = Join-Path $data 'sessions\larp\data\7952987A\saves\example.sav'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $save) | Out-Null
Set-Content -LiteralPath $save -Value 'kept' -NoNewline
Set-Content -LiteralPath (Join-Path $data 'auto-update') -Value 'false' -NoNewline
$expected = (Get-FileHash (Join-Path $portable 'README.md')).Hash
foreach ($folder in @($root, $portable)) {
    $asset = if ($folder -eq $root) { 'Dayline-Setup.exe' } else { 'Dayline-Win64.zip' }
    $work = Join-Path $folder '.dayline-update-WinTest'
    New-Item -ItemType Directory -Path $work | Out-Null
    Copy-Item $index (Join-Path $work 'index.json')
    Copy-Item (Join-Path $dir $asset) $work
    Copy-Item (Join-Path $folder 'WebView2Loader.dll') $work
    $app = Join-Path $folder 'dayline.exe'
    $helper = Join-Path $work 'Dayline-Update.exe'
    Copy-Item $app $helper
    $readme = Join-Path $folder 'README.md'
    Set-Content -LiteralPath $readme -Value 'old-release'
    $parent = Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d /c exit 0' -PassThru -Wait
    $child = Start-Process -FilePath $helper -WorkingDirectory $work -ArgumentList @($parent.Id, $tag) -PassThru
    if (-not $child.WaitForExit(240000)) { throw "Updater timed out for $asset" }
    if ($child.ExitCode -ne 0 -or (Get-FileHash $readme).Hash -ne $expected) { throw "Update failed for $asset" }
    if ((Get-Content -Raw $save) -ne 'kept') { throw 'Unexpected saved progress change' }
    for ($i = 0; $i -lt 60 -and (Test-Path $work); $i++) { Start-Sleep -Milliseconds 500 }
    if (Test-Path $work) { throw "Relaunch did not clean the helper for $asset" }
    Get-Process -Name dayline -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } | Stop-Process -Force
    Write-Output "Verified $asset with the public signed index, restore of program files, data retention and relaunch."
}
