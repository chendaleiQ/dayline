# Exercise the actual updater in a disposable, empty Windows CI profile.
param([Parameter(Mandatory=$true)][string] $Directory, [switch] $OriginOnly)
$ErrorActionPreference = 'Stop'
$dir = (Resolve-Path $Directory).Path
$tag = 'v' + (Get-Content -Raw package.json | ConvertFrom-Json).version
$root = Join-Path $env:LOCALAPPDATA 'Programs\Dayline'
$data = Join-Path $env:LOCALAPPDATA 'Dayline'
$portable = Join-Path $env:RUNNER_TEMP 'dayline-live-portable'
$index = Join-Path $env:RUNNER_TEMP 'dayline-live-index.json'
if ((Test-Path $root) -or (Test-Path $data) -or (Test-Path $portable)) { throw 'Clean runner required' }
$origin = 'https://codex-reset.opentunnel.asia/dayline-updates'
$cos = 'https://main-1300270325.cos.ap-shanghai.myqcloud.com/dayline-updates'
# Ignore curl configuration and require the exact HTTP status without following redirects.
$options = @('--disable', '--silent', '--show-error', '--fail', '--retry', '3', '--max-time', '40')
function Get-LiveIndex([string]$url, [string]$path) {
    $status = curl.exe @options --max-filesize 2097152 -o $path -w '%{http_code}' "$url/index.json"
    if ($LASTEXITCODE -ne 0 -or $status -ne '200') { throw "Index unavailable at $url ($status)" }
}
Get-LiveIndex $origin $index
$download = $origin
if (!$OriginOnly) {
    Get-LiveIndex $cos "$index.cos"
    if ((Get-FileHash $index).Hash -ne (Get-FileHash "$index.cos").Hash) { throw 'COS and origin indexes differ' }
    $download = $cos
}
$meta = (Get-Content $index -Raw | ConvertFrom-Json).payload | ConvertFrom-Json
if ($meta.releases[0].tag -ne $tag) { throw 'Unexpected live version' }
foreach ($asset in @('Dayline-Setup.exe', 'Dayline-Win64.zip')) {
    $file = [IO.File]::OpenRead((Join-Path $dir $asset))
    try {
        $size = $file.Length
        $file.Position = 4096
        $sample = [byte[]]::new(4096)
        if ($file.Read($sample, 0, $sample.Length) -ne $sample.Length) { throw "Short local file: $asset" }
    } finally { $file.Dispose() }
    $format = '%{http_code} %{size_download} %header{content-range}'
    $range = curl.exe @options --max-filesize 4096 --range 4096-8191 -o "$index.part" -w $format "$download/$tag/$asset"
    if ($LASTEXITCODE -ne 0 -or $range -ne "206 4096 bytes 4096-8191/$size") { throw "Invalid range for $asset at $download ($range)" }
    if ([Convert]::ToBase64String($sample) -cne [Convert]::ToBase64String([IO.File]::ReadAllBytes("$index.part"))) {
        throw "Download bytes differ for $asset at $download"
    }
}
Write-Output "Verified matching ranges for both Windows packages at $download."
$base = if (Test-Path 'previous/Dayline-Win64.zip') { (Resolve-Path 'previous').Path } else { $dir }
[IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $base 'Dayline-Win64.zip'),$portable)
$installer = Start-Process -FilePath (Join-Path $base 'Dayline-Setup.exe') -ArgumentList '/S' -Wait -PassThru
if ($installer.ExitCode -ne 0) { throw 'Initial install failed' }
$save = Join-Path $data 'sessions\bogdy\data\7952987A\saves\example.sav'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $save) | Out-Null
Set-Content -LiteralPath $save -Value 'kept' -NoNewline
Set-Content -LiteralPath (Join-Path $data 'auto-update') -Value 'false' -NoNewline
$config = Join-Path $data 'config.json'
Set-Content -LiteralPath $config -Value '{"core":"bogdy","plugins":{"kerosene":false,"bogdymenu":true}}' -NoNewline
$zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $dir 'Dayline-Win64.zip'))
function Expected-Hash([string]$name) {
    $stream = $zip.GetEntry($name).Open()
    try { return (Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
}
$expected = Expected-Hash 'README.md'
$exeHash = Expected-Hash 'dayline.exe'
$zip.Dispose()
foreach ($folder in @($root, $portable)) {
    $asset = if ($folder -eq $root) { 'Dayline-Setup.exe' } else { 'Dayline-Win64.zip' }
    $work = Join-Path $folder '.dayline-update-WinTest'
    New-Item -ItemType Directory -Path $work | Out-Null
    Copy-Item $index (Join-Path $work 'index.json')
    Copy-Item (Join-Path $dir $asset) $work
    Copy-Item (Join-Path $folder 'WebView2Loader.dll') $work
    $app = Join-Path $folder 'dayline.exe'
    if ($base -ne $dir -and (Get-FileHash $app).Hash -eq $exeHash) { throw 'Expected an older helper' }
    $helper = Join-Path $work 'Dayline-Update.exe'
    Copy-Item $app $helper
    $readme = Join-Path $folder 'README.md'
    Set-Content -LiteralPath $readme -Value 'old-release'
    $parent = Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d /c exit 0' -PassThru -Wait
    $child = Start-Process -FilePath $helper -WorkingDirectory $work -ArgumentList @($parent.Id, $tag) -PassThru
    if (-not $child.WaitForExit(240000)) { throw "Updater timed out for $asset" }
    if ($child.ExitCode -ne 0 -or (Get-FileHash $readme).Hash -ne $expected) { throw "Update failed for $asset" }
    if ((Get-FileHash $app).Hash -ne $exeHash) { throw 'Wrong launcher after update' }
    if ((Get-Content -Raw $save) -ne 'kept') { throw 'Unexpected saved progress change' }
    for ($i = 0; $i -lt 60 -and (Test-Path $work); $i++) { Start-Sleep -Milliseconds 500 }
    if (Test-Path $work) { throw "Relaunch did not clean the helper for $asset" }
    Get-Process -Name dayline -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } | Stop-Process -Force
    Write-Output "Verified $asset with the public signed index, restore of program files, data retention and relaunch."
}
