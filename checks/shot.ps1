# Saves the client area of a window as the screen shows it, video included: shot.ps1 <process id> then one PNG path per line.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;using System.Runtime.InteropServices;
public static class Win{
 [StructLayout(LayoutKind.Sequential)]public struct R{public int L,T,Right,B;}
 [StructLayout(LayoutKind.Sequential)]public struct P{public int X,Y;}
 [DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
 [DllImport("user32.dll")]public static extern bool GetClientRect(IntPtr h,out R r);
 [DllImport("user32.dll")]public static extern bool ClientToScreen(IntPtr h,ref P p);
 [DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int c,uint f);
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))
$h=(Get-Process -Id $args[0]).MainWindowHandle
[void][Win]::SetWindowPos($h,[IntPtr](-1),20,20,1500,950,0x50)
'ready'
while($null -ne ($line=[Console]::In.ReadLine())){
 $r=New-Object Win+R;$p=New-Object Win+P;[void][Win]::GetClientRect($h,[ref]$r);[void][Win]::ClientToScreen($h,[ref]$p)
 $b=New-Object Drawing.Bitmap $r.Right,$r.B;$g=[Drawing.Graphics]::FromImage($b);$g.CopyFromScreen($p.X,$p.Y,0,0,$b.Size);$b.Save($line);$g.Dispose();$b.Dispose()
 'done'
}
