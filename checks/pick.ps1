# Types a path into the open file dialog of one process and accepts it. No mouse is used.
param([uint32]$app,[string]$file)
Add-Type @'
using System;using System.Text;using System.Runtime.InteropServices;
public static class D{
 public delegate bool P(IntPtr h,IntPtr l);
 [DllImport("user32.dll")]public static extern bool EnumWindows(P p,IntPtr l);
 [DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetClassName(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")]public static extern IntPtr GetDlgItem(IntPtr h,int id);
 [DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr SendMessage(IntPtr h,uint m,IntPtr w,string l);
 [DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 public static string Pick(uint pid,string file){string r="no dialog";EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var c=new StringBuilder(99);GetClassName(h,c,99);if(p==pid&&c.ToString()=="#32770"&&IsWindowVisible(h)){var t=new StringBuilder(99);GetWindowText(h,t,99);IntPtr e=GetDlgItem(h,0x47c);if(e==IntPtr.Zero)e=GetDlgItem(h,0x480);SendMessage(e,0xC,IntPtr.Zero,file);PostMessage(h,0x111,(IntPtr)1,IntPtr.Zero);r="picked in "+t+" "+e;return false;}return true;},IntPtr.Zero);return r;}
}
'@
[D]::Pick($app,$file)
