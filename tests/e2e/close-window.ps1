# Sends WM_CLOSE to one window of a process, like a click on its close button.
param([int]$ProcessId, [string]$Title)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Windows {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  public static bool Close(uint processId, string title) {
    bool found = false;
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      var text = new StringBuilder(256); GetWindowText(window, text, 256);
      if (owner == processId && text.ToString() == title) { PostMessage(window, 0x10, IntPtr.Zero, IntPtr.Zero); found = true; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@
if (-not [Windows]::Close($ProcessId, $Title)) { exit 1 }
