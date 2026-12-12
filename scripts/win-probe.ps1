# 唯讀的視窗探測工具（給 CDP 驗收用）
#
# 只做「列出視窗、量某個標題的矩形」兩件事 —— **刻意沒有**搬視窗／叫前景／送滑鼠。
# 理由：滑鼠和焦點是使用者共用的資源，驗收腳本不該偷偷搶（搶過一次，還在用的時候被奪走）。
# 真的需要人工拖曳時，叫人自己拖，或只在明確同意下用 `tmp/` 的一次性腳本。
#
# 也刻意沒有「關視窗」：比對標題送 WM_CLOSE 會連正在跑的終端機一起關掉
# （它的標題就含 `pi desktop`），踩過兩次。
#
# 用法：
#   pwsh -NoProfile -File scripts/win-probe.ps1 -Action titles
#   pwsh -NoProfile -File scripts/win-probe.ps1 -Action rects -Title "Pi desktop"
#
# -Action titles：把所有可見視窗寫成 JSON（UTF-8 無 BOM，預設 tmp/win-titles.json）
# -Action rects ：輸出 `<hwnd>|<x>,<y>,<w>,<h>,<title>`（標題完全相等才命中）
param(
  [Parameter(Mandatory = $true)][ValidateSet("titles", "rects")][string]$Action,
  [string]$Title,
  [string]$Out = "tmp/win-titles.json"
)

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class WinProbe {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextLength(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
}
"@

# 收集視窗用 script 變數：PowerShell 的函式「回傳 ArrayList」會被 pipeline 展開，
# 展開後再 `@()` 收起來常常變成「陣列包陣列」（踩過：`-f` 直接炸 Int32 轉型）。
$script:Found = New-Object System.Collections.Generic.List[object]

$collector = [WinProbe+EnumWindowsProc]{
  param($hWnd, $lParam)
  if ([WinProbe]::IsWindowVisible($hWnd)) {
    $len = [WinProbe]::GetWindowTextLength($hWnd)
    if ($len -gt 0) {
      $sb = New-Object System.Text.StringBuilder ($len + 1)
      [void][WinProbe]::GetWindowText($hWnd, $sb, $sb.Capacity)
      $rect = New-Object WinProbe+RECT
      [void][WinProbe]::GetWindowRect($hWnd, [ref]$rect)
      $script:Found.Add([pscustomobject]@{
        hwnd  = $hWnd.ToInt64()
        title = $sb.ToString()
        x     = [int]$rect.Left
        y     = [int]$rect.Top
        w     = [int]($rect.Right - $rect.Left)
        h     = [int]($rect.Bottom - $rect.Top)
      })
    }
  }
  return $true
}
[void][WinProbe]::EnumWindows($collector, [IntPtr]::Zero)

$windows = $script:Found.ToArray()

switch ($Action) {
  "titles" {
    $json = ConvertTo-Json -InputObject $windows -Depth 3 -Compress
    $dir = Split-Path -Parent $Out
    if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
    $absolute = [IO.Path]::Combine((Resolve-Path -LiteralPath ".").Path, $Out)
    [IO.File]::WriteAllText($absolute, $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Output ("wrote {0} ({1} windows)" -f $Out, $windows.Count)
  }
  "rects" {
    if (-not $Title) { throw "-Action rects 需要 -Title（完全相等的視窗標題）" }
    $hit = $null
    foreach ($window in $windows) {
      if ($window.title -ceq $Title) { $hit = $window; break }
    }
    if (-not $hit) { throw "找不到標題完全等於 '$Title' 的視窗" }
    Write-Output "$($hit.hwnd)|$($hit.x),$($hit.y),$($hit.w),$($hit.h),$($hit.title)"
  }
}
