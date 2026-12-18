# This job has no write token, release key, shared user profile or game data.
param([Parameter(Mandatory=$true)][string] $Directory)
$ErrorActionPreference = 'Stop'
$dir = (Resolve-Path $Directory).Path
$setup = Join-Path $dir 'Dayline-Setup.exe'
$root = Join-Path $env:LOCALAPPDATA 'Programs\Dayline'
$homeDir = Join-Path $env:LOCALAPPDATA 'Dayline'
$zipRoot = Join-Path $env:RUNNER_TEMP 'portable'
$expected = (Get-Content -Raw package.json | ConvertFrom-Json).version
if ((Test-Path $root) -or (Test-Path $homeDir) -or (Test-Path $zipRoot)) { throw 'Need a clean Windows runner' }
function Run-Installer([string] $exe) {
    $p = Start-Process -FilePath $exe -ArgumentList '/S' -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "Installer exited with $($p.ExitCode)" }
}
function Verify-Installed {
    $arp = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Dayline'
    if ((Get-ItemProperty $arp).DisplayVersion -ne $expected) { throw 'Wrong installed version' }
    foreach ($file in Get-ChildItem -LiteralPath $zipRoot -Recurse -File) {
        $relative = [IO.Path]::GetRelativePath($zipRoot,$file.FullName)
        $other = Join-Path $root $relative
        if ((Get-FileHash $other).Hash -ne (Get-FileHash $file.FullName).Hash) {
            throw "Installed file does not match ZIP $relative"
        }
    }
}
[IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $dir 'Dayline-Win64.zip'),$zipRoot)
Run-Installer $setup
Verify-Installed
$save = Join-Path $homeDir 'sessions\vodka\data\7952987A\saves\example.sav'
New-Item -Type Directory -Force -Path (Split-Path -Parent $save) | Out-Null
$private = @($save,(Join-Path $homeDir 'config.json'),(Join-Path $root 'user-note.txt'))
foreach ($file in $private) { Set-Content -LiteralPath $file -Value 'retain-me' -NoNewline }
Set-Content -LiteralPath (Join-Path $root 'README.md') -Value 'old-release'
Run-Installer $setup
Verify-Installed
Run-Installer (Join-Path $root 'Uninstall.exe')
if (Test-Path (Join-Path $root 'dayline.exe')) { throw 'Uninstall left the executable behind' }
foreach ($file in $private) {
    if ((Get-Content -Raw $file) -ne 'retain-me') { throw "User file changed $file" }
}
Write-Output "Verified $expected clean install, overlay, uninstall, data retention and ZIP parity."
