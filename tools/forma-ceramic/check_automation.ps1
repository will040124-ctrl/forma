# Requires PowerShell 7 on Windows with the .NET desktop libraries.
# Addresses only windows owned by the two isolated, silent preview processes.
[CmdletBinding()]
param(
    [string]$Player = "$PSScriptRoot/../../target/release/forma-hifi.exe"
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Player).Path
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName UIAutomationClient
if (-not ('FormaPreviewWindow' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;

public static class FormaPreviewWindow {
    delegate bool Callback(IntPtr hwnd, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback cb, IntPtr p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder title, int n);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    static bool Owned(int pid, IntPtr h) {
        int owner; GetWindowThreadProcessId(h, out owner);
        return owner == pid;
    }
    public static IntPtr Find(int pid, string title) {
        var hwnd = IntPtr.Zero;
        EnumWindows((h,p) => {
            if (!Owned(pid,h)) return true;
            var text = new StringBuilder(256);
            GetWindowText(h, text, text.Capacity);
            if (text.ToString() != title) return true;
            hwnd = h;
            return false;
        }, IntPtr.Zero);
        return hwnd;
    }
    public static void Paint(int pid, IntPtr h) {
        if (Owned(pid,h)) PostMessage(h, 15, IntPtr.Zero, IntPtr.Zero);
    }
    public static void Close(int pid, IntPtr h) {
        if (Owned(pid,h)) PostMessage(h, 16, IntPtr.Zero, IntPtr.Zero);
    }
}
'@
}

function Get-FormaPreviewRanges([int]$processId, [IntPtr]$hwnd) {
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    if ($window.Current.ProcessId -ne $processId) { throw 'Unexpected window' }
    $criteria = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::Slider)
    $ranges = @{}
    foreach ($node in $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $criteria)) {
        $info = $node.Current
        if ($info.ProcessId -ne $processId) { throw 'Unexpected slider owner' }
        $range = $node.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern)
        if ($range.Current.Maximum -le $range.Current.Minimum) { continue }
        if ($ranges.ContainsKey($info.Name)) { throw "Ambiguous slider $($info.Name)" }
        if (!$info.IsKeyboardFocusable -or !$info.IsEnabled -or $range.Current.IsReadOnly) {
            throw "Inaccessible slider $($info.Name)"
        }
        $ranges[$info.Name] = $range
    }
    $ranges
}

function Test-FormaRangeInput([string]$flag, [string]$title, [System.Collections.IDictionary]$requests) {
    $app = Start-Process -FilePath $exe -WorkingDirectory (Split-Path -Parent $exe) -ArgumentList $flag -WindowStyle Hidden -PassThru
    $hwnd = [IntPtr]::Zero
    try {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($app.HasExited) { throw "Preview exited $($app.ExitCode)" }
            if ($clock.ElapsedMilliseconds -gt 15000) { throw "No controls for $flag" }
            Start-Sleep -Milliseconds 100
            $hwnd = [FormaPreviewWindow]::Find($app.Id, $title)
            if ($hwnd -eq [IntPtr]::Zero) { continue }
            # AccessKit initially publishes only the root. Permit the animated
            # settings page to finish mounting before checking the node list.
            [FormaPreviewWindow]::Paint($app.Id, $hwnd)
            $sliders = Get-FormaPreviewRanges $app.Id $hwnd
            if (@($requests.Keys | Where-Object { !$sliders.ContainsKey($_) }).Count -eq 0) { break }
        } while ($true)
        foreach ($name in $requests.Keys) {
            $target, $min, $max, $step = $requests[$name]
            $range = $sliders[$name]
            $from = $range.Current
            if ($from.Minimum -ne $min -or $from.Maximum -ne $max -or [Math]::Abs($from.SmallChange - $step) -gt 0.00001) {
                throw "Wrong scale for $name"
            }
            $expected = @{}
            foreach ($key in $sliders.Keys) { $expected[$key] = $sliders[$key].Current.Value }
            $initial = $expected[$name]
            if ([Math]::Abs($initial - $target) -lt 0.0001) { throw "No change requested for $name" }
            $expected[$name] = $target
            $range.SetValue($target)
            for ($attempt = 0; $attempt -lt 20; $attempt++) {
                [FormaPreviewWindow]::Paint($app.Id, $hwnd)
                Start-Sleep -Milliseconds 90
                $sliders = Get-FormaPreviewRanges $app.Id $hwnd
                if ($sliders.ContainsKey($name) -and [Math]::Abs($sliders[$name].Current.Value - $target) -lt 0.0001) { break }
            }
            foreach ($key in $expected.Keys) {
                if (!$sliders.ContainsKey($key) -or [Math]::Abs($sliders[$key].Current.Value - $expected[$key]) -gt 0.0001) {
                    throw "After changing $name, expected $key to be $($expected[$key]), got $($sliders[$key].Current.Value)"
                }
            }
            [PSCustomObject]@{ label=$name; min=$min; max=$max; step=$step; initial=$initial; requested=$target
                actual=$sliders[$name].Current.Value; otherValuesChecked=($expected.Count - 1) }
        }
    } finally {
        if (!$app.HasExited -and $hwnd -ne [IntPtr]::Zero) { [FormaPreviewWindow]::Close($app.Id, $hwnd) }
        if (!$app.WaitForExit(10000)) { throw "Test process $($app.Id) did not close" }
        $code = $app.ExitCode
        $app.Dispose()
        if ($code -ne 0) { throw "Preview failed with exit code $code" }
    }
}

Test-FormaRangeInput '--preview-relief' 'Forma · 按键体验' ([ordered]@{
    '音量' = @(0.61, 0, 1, 0.01)
    '播放进度' = @(14.25, 0, 48, 1)
})
$eq = [ordered]@{}
$index = 0
foreach ($band in 31,62,125,250,500,1000,2000,4000,8000,16000) {
    $index++
    $gain = if ($index % 2) { -0.5 * $index } else { 0.5 * $index }
    $eq["均衡器 $band Hz"] = @($gain, -12, 12, 0.5)
}
$eq['前置增益'] = @(-1.5, -12, 6, 0.5)
Test-FormaRangeInput '--preview-controls' 'Forma · 陶瓷控件预览' $eq
