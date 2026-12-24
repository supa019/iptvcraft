# Line protocol for p15-embedded.cjs. Reads one screen point, never stores pictures.
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;using System.Diagnostics;using System.Runtime.InteropServices;
public static class Fixture{
 [StructLayout(LayoutKind.Sequential)]public struct R{public int L,T,Right,B;}
 [StructLayout(LayoutKind.Sequential)]public struct P{public int X,Y;}
 [DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
 [DllImport("user32.dll")]static extern bool GetClientRect(IntPtr h,out R r);
 [DllImport("user32.dll")]static extern bool ClientToScreen(IntPtr h,ref P p);
 [DllImport("user32.dll")]static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int c,uint f);
 [DllImport("user32.dll")]static extern IntPtr GetDC(IntPtr h);
 [DllImport("user32.dll")]static extern int ReleaseDC(IntPtr h,IntPtr d);
 [DllImport("gdi32.dll")]static extern uint GetPixel(IntPtr d,int x,int y);
 public static int X,Y;
 public static int[] Place(IntPtr h){
  SetWindowPos(h,new IntPtr(-1),40,40,1280,800,0x40);
  System.Threading.Thread.Sleep(500);
  R r;P p=new P();GetClientRect(h,out r);ClientToScreen(h,ref p);
  X=p.X+r.Right/2;Y=p.Y+(int)(r.B*0.45);
  return new[]{r.Right,r.B};
 }
 [DllImport("user32.dll")]static extern IntPtr WindowFromPoint(P p);
 [DllImport("user32.dll")]static extern int GetWindowThreadProcessId(IntPtr h,out int id);
 public static string Point(){P p=new P();p.X=X;p.Y=Y;int id;GetWindowThreadProcessId(WindowFromPoint(p),out id);IntPtr d=GetDC(IntPtr.Zero);uint c=GetPixel(d,X,Y);ReleaseDC(IntPtr.Zero,d);return X+","+Y+" bgr "+c.ToString("x6")+" pid "+id;}
 public static bool Color(string name,int limit){
  var w=Stopwatch.StartNew();IntPtr d=GetDC(IntPtr.Zero);
  try{while(w.ElapsedMilliseconds<limit){
   uint c=GetPixel(d,X,Y);int r=(int)(c&255),g=(int)(c>>8&255),b=(int)(c>>16&255);
   bool ok=name=="red"?r>180&&g<90&&b<90:name=="green"?g>80&&r<80&&b<80:name=="blue"?b>180&&r<90&&g<90:r>200&&g>200&&b>200;
   if(ok)return true;
   System.Threading.Thread.Sleep(1);
  }}finally{ReleaseDC(IntPtr.Zero,d);}
  return false;
 }
}
'@
[void][Fixture]::SetProcessDpiAwarenessContext([IntPtr](-4))
function Get-Tree([int]$id){
 $rows=Get-CimInstance Win32_Process -Property ParentProcessId,ProcessId
 $ids=@($id)
 do{$n=$ids.Count;foreach($r in $rows){if($r.ParentProcessId -in $ids -and $r.ProcessId -notin $ids){$ids+=$r.ProcessId}}}while($n -ne $ids.Count)
 @(Get-Process -Id $ids -ErrorAction SilentlyContinue)
}
while($null -ne ($line=[Console]::In.ReadLine())){
 try{
  $a=$line.Split(' ')
  $out=switch($a[0]){
   'window'{
    $h=[IntPtr]::Zero
    for($i=0;$i -lt 100 -and $h -eq [IntPtr]::Zero;$i++){$h=(Get-Process -Id $a[1]).MainWindowHandle;if($h -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 100}}
    if($h -eq [IntPtr]::Zero){throw 'no window'}
    $s=[Fixture]::Place($h);@{width=$s[0];height=$s[1]}
   }
   'color'{if(![Fixture]::Color($a[1],[int]$a[2])){throw "color $($a[1]) not shown"};@{ok=1}}
   'cpu'{
    $before=Get-Tree $a[1];$start=@{};foreach($p in $before){$start[$p.Id]=$p.TotalProcessorTime.TotalMilliseconds}
    $w=[Diagnostics.Stopwatch]::StartNew();Start-Sleep -Milliseconds ([int]$a[2])
    $cpu=0.0;$ws=0L;$private=0L;$n=0
    foreach($p in $before){$p.Refresh();if($p.HasExited){continue};$cpu+=$p.TotalProcessorTime.TotalMilliseconds-$start[$p.Id];$ws+=$p.WorkingSet64;$private+=$p.PrivateMemorySize64;$n++}
    @{percent=[Math]::Round($cpu*100/$w.Elapsed.TotalMilliseconds,2);count=$n;workingSet=$ws;privateBytes=$private}
   }
   'point'{@{point=[Fixture]::Point()}}
   'close'{[void](Get-Process -Id $a[1]).CloseMainWindow();@{ok=1}}
  }
  [Console]::Out.WriteLine(($out | ConvertTo-Json -Compress))
 }catch{[Console]::Out.WriteLine((@{error=[string]$_} | ConvertTo-Json -Compress))}
}
