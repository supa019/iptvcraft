# Copy the icon, version and manifest of the pinned mpv.exe into the small one.
param([Parameter(Mandatory)][string]$From,[Parameter(Mandatory)][string]$To)
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;using System.ComponentModel;using System.Runtime.InteropServices;
public static class CraftRes{
 delegate bool T(IntPtr m,IntPtr t,IntPtr p);delegate bool N(IntPtr m,IntPtr t,IntPtr n,IntPtr p);delegate bool L(IntPtr m,IntPtr t,IntPtr n,ushort l,IntPtr p);
 const string K="kernel32.dll";
 [DllImport(K,CharSet=CharSet.Unicode,SetLastError=true)]static extern IntPtr LoadLibraryExW(string f,IntPtr h,uint x);
 [DllImport(K)]static extern bool FreeLibrary(IntPtr m);
 [DllImport(K,SetLastError=true)]static extern bool EnumResourceTypesW(IntPtr m,T f,IntPtr p);
 [DllImport(K,SetLastError=true)]static extern bool EnumResourceNamesW(IntPtr m,IntPtr t,N f,IntPtr p);
 [DllImport(K,SetLastError=true)]static extern bool EnumResourceLanguagesW(IntPtr m,IntPtr t,IntPtr n,L f,IntPtr p);
 [DllImport(K,SetLastError=true)]static extern IntPtr FindResourceExW(IntPtr m,IntPtr t,IntPtr n,ushort l);
 [DllImport(K)]static extern IntPtr LoadResource(IntPtr m,IntPtr r);[DllImport(K)]static extern IntPtr LockResource(IntPtr r);[DllImport(K)]static extern uint SizeofResource(IntPtr m,IntPtr r);
 [DllImport(K,CharSet=CharSet.Unicode,SetLastError=true)]static extern IntPtr BeginUpdateResourceW(string f,bool d);
 [DllImport(K,SetLastError=true)]static extern bool UpdateResourceW(IntPtr u,IntPtr t,IntPtr n,ushort l,IntPtr d,uint s);
 [DllImport(K,SetLastError=true)]static extern bool EndUpdateResourceW(IntPtr u,bool d);
 static void Must(bool ok){if(!ok)throw new Win32Exception();}
 public static int Copy(string a,string b){int c=0;IntPtr m=LoadLibraryExW(a,IntPtr.Zero,0x22);Must(m!=IntPtr.Zero);IntPtr u=BeginUpdateResourceW(b,true);Must(u!=IntPtr.Zero);
  Must(EnumResourceTypesW(m,(x,t,p)=>{EnumResourceNamesW(m,t,(y,ty,n,q)=>{EnumResourceLanguagesW(m,ty,n,(z,tz,nz,l,r)=>{IntPtr h=FindResourceExW(m,tz,nz,l);Must(UpdateResourceW(u,tz,nz,l,LockResource(LoadResource(m,h)),SizeofResource(m,h)));c++;return true;},IntPtr.Zero);return true;},IntPtr.Zero);return true;},IntPtr.Zero));
  Must(EndUpdateResourceW(u,false));FreeLibrary(m);return c;}
}
'@
"Resources $([CraftRes]::Copy((Resolve-Path -LiteralPath $From).ProviderPath,(Resolve-Path -LiteralPath $To).ProviderPath))"
