param(
    [Parameter(Mandatory = $true)][string]$OutPath,
    [switch]$Maximize
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class GfWin {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc lpEnumFunc, IntPtr lParam);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
  [StructLayout(LayoutKind.Sequential)]
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
}
"@

$script:found = [IntPtr]::Zero
$callback = [GfWin+EnumProc]{
    param($hWnd, $lParam)
    if (-not [GfWin]::IsWindowVisible($hWnd)) { return $true }
    $text = New-Object System.Text.StringBuilder 256
    [void][GfWin]::GetWindowText($hWnd, $text, $text.Capacity)
    if ($text.ToString() -eq "GainForge") {
        $script:found = $hWnd
        return $false
    }
    return $true
}
[void][GfWin]::EnumWindows($callback, [IntPtr]::Zero)
if ($script:found -eq [IntPtr]::Zero) {
    throw "GainForge window not found"
}

if ($Maximize) {
    [void][GfWin]::ShowWindow($script:found, 3)
    [void][GfWin]::SetForegroundWindow($script:found)
    Start-Sleep -Milliseconds 500
}

$rect = New-Object GfWin+RECT
[void][GfWin]::GetWindowRect($script:found, [ref]$rect)
$width = [Math]::Max(1, $rect.Right - $rect.Left)
$height = [Math]::Max(1, $rect.Bottom - $rect.Top)
$bitmap = New-Object System.Drawing.Bitmap $width, $height
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$hdc = $graphics.GetHdc()
$printed = [GfWin]::PrintWindow($script:found, $hdc, 2)
$graphics.ReleaseHdc($hdc)
if (-not $printed) {
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, (New-Object System.Drawing.Size $width, $height))
}
$graphics.Dispose()

$dir = Split-Path -Parent $OutPath
if ($dir -and -not (Test-Path $dir)) {
    New-Item -ItemType Directory -Path $dir | Out-Null
}
$bitmap.Save($OutPath, [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()
Write-Output "saved $OutPath ${width}x${height} printed=$printed rect=$($rect.Left),$($rect.Top)"
