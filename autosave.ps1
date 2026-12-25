# Switches on "Automatically save original screenshots" of the Snipping Tool, so that SnipFix has a file to
# bring back. Close the Snipping Tool first. The old settings stay beside as settings.dat.before-snipfix.
Add-Type @'
using System; using System.Runtime.InteropServices;
public class Hive {
  const int Bool = 0x5f5e10b; // how a packaged app stores a bool: the byte, then a FILETIME
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int RegLoadAppKey(string f, out IntPtr k, int sam, int opt, int r);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int RegOpenKeyEx(IntPtr k, string s, int o, int sam, out IntPtr r);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int RegSetValueEx(IntPtr k, string n, int r, int type, byte[] d, int len);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int RegQueryValueEx(IntPtr k, string n, IntPtr r, out int type, byte[] d, ref int len);
  [DllImport("advapi32.dll")] static extern int RegCloseKey(IntPtr k);
  static void Check(int e, string what) { if (e != 0) throw new Exception(what + ": error " + e); }
  public static string Switch(string file, string name) {
    IntPtr root, state; Check(RegLoadAppKey(file, out root, 0xF003F, 0, 0), "open the settings");
    try {
      Check(RegOpenKeyEx(root, "LocalState", 0, 0xF003F, out state), "LocalState");
      try {
        int type, len = 9; var d = new byte[9];
        Check(RegQueryValueEx(state, name, IntPtr.Zero, out type, d, ref len), name);
        if (type != Bool || len != 9) throw new Exception(name + " is not a switch");
        byte was = d[0]; d[0] = 1; BitConverter.GetBytes(DateTime.UtcNow.ToFileTimeUtc()).CopyTo(d, 1);
        Check(RegSetValueEx(state, name, 0, Bool, d, 9), "write");
        Check(RegQueryValueEx(state, name, IntPtr.Zero, out type, d, ref len), "read back");
        return name + ": " + was + " -> " + d[0];
      } finally { RegCloseKey(state); }
    } finally { RegCloseKey(root); }
  }
}
'@
if (Get-Process SnippingTool -ErrorAction SilentlyContinue) { 'Close the Snipping Tool first.'; exit 1 }
$file = "$env:LOCALAPPDATA\Packages\Microsoft.ScreenSketch_8wekyb3d8bbwe\Settings\settings.dat"
if (-not (Test-Path "$file.before-snipfix")) { Copy-Item $file "$file.before-snipfix" -ErrorAction Stop }
[Hive]::Switch($file, 'AutoSaveCaptures')
