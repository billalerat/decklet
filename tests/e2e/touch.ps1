# Injects real Windows touches, and reports what they did to the cursor and to the active window.
# Usage: touch.ps1 -Gesture "x,y,ms;x,y,ms;..." [-Gesture2 "..."] [-Repeat n] [-WindowProcess pid] [-MoveTo ...] [-Origin]
# -MoveTo x,y,w,h places the window; -Origin gives the position of its content.
# With -WindowProcess, refuses to touch anything but that program.
# Each gesture is one finger: goes down at the first point, visits the others, and lifts at the last.
param(
    [string]$Gesture = '',
    [string]$Gesture2 = '',
    [int]$Repeat = 1,
    [int]$WindowProcess = 0,
    [string]$WindowTitle = 'Deck virtuel',
    [string]$MoveTo = '',
    [switch]$Origin
)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class Touch {
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct POINTER_INFO {
        public int Type; public uint Id, FrameId; public int Flags; public IntPtr Device, Target; public POINT Pixel, Himetric, PixelRaw, HimetricRaw;
        public uint Time, History; public int InputData; public uint KeyStates; public ulong Counter; public int Change; }
    [StructLayout(LayoutKind.Sequential)] struct TOUCH_INFO { public POINTER_INFO P; public int Flags, Mask; public RECT Contact, ContactRaw; public uint Orientation, Pressure; }
    [DllImport("user32.dll", SetLastError = true)] static extern bool InitializeTouchInjection(uint max, uint mode);
    [DllImport("user32.dll", SetLastError = true)] static extern bool InjectTouchInput(uint n, [In] TOUCH_INFO[] c);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool EnumWindows(Proc p, IntPtr l);
    delegate bool Proc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hg, uint f);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, int f);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    public static int ProcessAt(int x, int y) { int p; GetWindowThreadProcessId(WindowFromPoint(new POINT { X = x, Y = y }), out p); return p; }

    public static string Describe(IntPtr h) {
        var t = new StringBuilder(200); var c = new StringBuilder(200); GetWindowText(h, t, 200); GetClassName(h, c, 200); return c + " / " + t; }
    public static string At(int x, int y) { var h = WindowFromPoint(new POINT { X = x, Y = y }); return Describe(h) + " < " + Describe(GetAncestor(h, 2)); }
    public static IntPtr Find(int pid, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => { int p; GetWindowThreadProcessId(h, out p); var t = new StringBuilder(200); GetWindowText(h, t, 200);
            if (p == pid && t.ToString() == title) { found = h; return false; } return true; }, IntPtr.Zero);
        return found; }

    static bool ready;
    static TOUCH_INFO Contact(uint id, int x, int y, int flags) {
        var i = new TOUCH_INFO { Mask = 7, Orientation = 90, Pressure = 512, Contact = new RECT { L = x - 4, T = y - 4, R = x + 4, B = y + 4 } };
        i.P.Type = 2; i.P.Id = id; i.P.Flags = flags; i.P.Pixel = new POINT { X = x, Y = y }; return i; }
    static void Send(params TOUCH_INFO[] c) { if (!InjectTouchInput((uint)c.Length, c)) throw new Exception("InjectTouchInput " + Marshal.GetLastWin32Error()); }
    const int Down = 0x10000 | 2 | 4, Move = 0x20000 | 2 | 4, Up = 0x40000;

    /// Plays one or two fingers. Points are {x, y, ms to get there}.
    public static void Play(int[][] a, int[][] b) {
        if (!ready) { if (!InitializeTouchInjection(5, 1)) throw new Exception("InitializeTouchInjection"); ready = true; }
        bool two = b != null && b.Length > 0;
        if (two) Send(Contact(0, a[0][0], a[0][1], Down), Contact(1, b[0][0], b[0][1], Down)); else Send(Contact(0, a[0][0], a[0][1], Down));
        int[] pa = a[0], pb = two ? b[0] : null;
        for (int k = 1; k < a.Length; k++) {
            int steps = Math.Max(1, a[k][2] / 10);
            for (int s = 1; s <= steps; s++) {
                Thread.Sleep(10); double f = (double)s / steps;
                var ca = Contact(0, (int)(pa[0] + (a[k][0] - pa[0]) * f), (int)(pa[1] + (a[k][1] - pa[1]) * f), Move);
                if (two) { var q = b[Math.Min(k, b.Length - 1)]; Send(ca, Contact(1, (int)(pb[0] + (q[0] - pb[0]) * f), (int)(pb[1] + (q[1] - pb[1]) * f), Move)); } else Send(ca);
            }
            pa = a[k]; if (two) pb = b[Math.Min(k, b.Length - 1)];
        }
        if (two) Send(Contact(0, pa[0], pa[1], Up), Contact(1, pb[0], pb[1], Up)); else Send(Contact(0, pa[0], pa[1], Up));
    }
}
'@
[void][Touch]::SetProcessDpiAwarenessContext([IntPtr](-4))

function Read-Points([string]$text) {
    $points = New-Object 'System.Collections.Generic.List[int[]]'
    foreach ($part in ($text -split ';' | Where-Object { $_ })) {
        $n = $part -split ','
        $points.Add([int[]]@([int]$n[0], [int]$n[1], $(if ($n.Count -gt 2) { [int]$n[2] } else { 0 })))
    }
    return , $points.ToArray()
}

if ($MoveTo -or $Origin) {
    $handle = [Touch]::Find($WindowProcess, $WindowTitle)
    if ($handle -eq [IntPtr]::Zero) { throw "Window not found: $WindowTitle" }
}
if ($Origin) {
    $corner = New-Object Touch+POINT
    [void][Touch]::ClientToScreen($handle, [ref]$corner)
    return "[$($corner.X),$($corner.Y)]"
}
if ($MoveTo) {
    $p = $MoveTo -split ',' | ForEach-Object { [int]$_ }
    [void][Touch]::SetWindowPos($handle, [IntPtr]::Zero, $p[0], $p[1], $p[2], $p[3], 0x14)
    Start-Sleep -Milliseconds 300
}
$results = @()
if ($Gesture) {
    $a = Read-Points $Gesture; $b = Read-Points $Gesture2
    foreach ($point in @($a) + @($b)) {
        $owner = [Touch]::ProcessAt($point[0], $point[1])
        if ($WindowProcess -and $owner -ne $WindowProcess) { throw "Another program covers $($point[0]),$($point[1]): $([Touch]::At($point[0], $point[1]))" }
    }
    foreach ($i in 1..$Repeat) {
        $before = New-Object Touch+POINT; $after = New-Object Touch+POINT
        $active = [Touch]::GetForegroundWindow()
        $under = [Touch]::At($a[0][0], $a[0][1])
        [void][Touch]::GetCursorPos([ref]$before)
        $startedAt = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        [Touch]::Play($a, $b)
        Start-Sleep -Milliseconds 60
        [void][Touch]::GetCursorPos([ref]$after)
        Start-Sleep -Milliseconds 90
        $now = [Touch]::GetForegroundWindow()
        $results += [pscustomobject]@{
            cursorMoved = [Math]::Abs($after.X - $before.X) + [Math]::Abs($after.Y - $before.Y)
            cursorAtTouch = ([Math]::Abs($after.X - $a[-1][0]) + [Math]::Abs($after.Y - $a[-1][1])) -lt 6
            focusKept = $active -eq $now
            under = $under
            startedAt = $startedAt
        }
    }
}
ConvertTo-Json @($results) -Compress
