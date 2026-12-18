# Disposable Windows runner only. Exercise the shipped WebView2 UI via UI Automation.
param([Parameter(Mandatory=$true)][string] $App)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class NativeWindow {
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int cmd);
}
'@
function Wait-For([string]$label, [scriptblock]$condition) {
    for ($i=0; $i -lt 80; $i++) {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 250
    }
    throw "Timeout waiting for $label"
}
function Find-Control([string]$name) {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $name)
    return $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Use-Control([string]$name) {
    Wait-For $name { $null -ne (Find-Control $name) }
    $item = Find-Control $name
    $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
$process = Start-Process -FilePath $App -WorkingDirectory (Split-Path $App) -PassThru
try {
    Wait-For 'Dayline window' { $process.Refresh(); $process.MainWindowHandle -ne 0 }
    $hwnd = $process.MainWindowHandle
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    Wait-For 'launcher controls' { $null -ne (Find-Control '按键绑定') }
    # check-install.ps1 leaves one pre-0.1.4 save in the disposable profile.
    $userData = Join-Path $env:LOCALAPPDATA 'Dayline'
    $old = Join-Path $userData 'sessions/vodka/data/7952987A/saves/example.sav'
    $shared = Join-Path $userData 'shared/data/7952987A/saves/example.sav'
    foreach ($path in @($old, $shared)) {
        if ((Get-Content -Raw -LiteralPath $path) -ne 'retain-me') { throw "Save migration failed $path" }
    }
    if ((Get-Item $old).LastWriteTimeUtc -ne (Get-Item $shared).LastWriteTimeUtc) {
        throw 'Save migration changed the original timestamp'
    }
    Use-Control '模组管理'
    foreach ($name in @('Kerosene · KR 菜单键', 'ViceMenu 菜单键', '召唤收藏车')) {
        Wait-For $name { $null -ne (Find-Control $name) }
    }
    Write-Output 'Dayline shared save migration, original retention, timestamps and trainer key controls passed.'
    Use-Control '最大化'
    Wait-For 'maximize' { [NativeWindow]::IsZoomed($hwnd) }
    Use-Control '还原'
    Wait-For 'restore' { -not [NativeWindow]::IsZoomed($hwnd) }
    Use-Control '最小化'
    Wait-For 'minimize' { [NativeWindow]::IsIconic($hwnd) }
    [NativeWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
    Wait-For 'show' { -not [NativeWindow]::IsIconic($hwnd) }
    Use-Control '关闭窗口'
    if (-not $process.WaitForExit(15000)) { throw 'Close button failed' }
    Write-Output "Dayline WebView2 window controls passed."
} finally {
    if (-not $process.HasExited) { $process.Kill() }
}
