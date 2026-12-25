# scripts\hidden.ps1 <script.ps1> [args]: runs a script, and every window it opens, on an invisible Windows desktop.
Add-Type @'
using System;using System.Runtime.InteropServices;
public class H{
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] public struct SI{public int cb;public string a,desk,t;public int x,y,w,h,cx,cy,f,fl;public short sw,r2;public IntPtr r3,i,o,e;}
 [StructLayout(LayoutKind.Sequential)] public struct PI{public IntPtr p,t;public int pid,tid;}
 [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr CreateDesktopW(string n,IntPtr a,IntPtr b,int f,uint acc,IntPtr s);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool CreateProcessW(string a,string c,IntPtr p,IntPtr t,bool i,int f,IntPtr e,string d,ref SI s,out PI o);
 [DllImport("kernel32.dll")] static extern int WaitForSingleObject(IntPtr h,int ms);
 public static string Run(string cmd,int ms){ if(CreateDesktopW("StowTest",IntPtr.Zero,IntPtr.Zero,0,0x10000000,IntPtr.Zero)==IntPtr.Zero) return "no desktop "+Marshal.GetLastWin32Error();
  var s=new SI();s.cb=Marshal.SizeOf(s);s.desk="winsta0\\StowTest";PI p; if(!CreateProcessW(null,cmd,IntPtr.Zero,IntPtr.Zero,false,0x08000000,IntPtr.Zero,null,ref s,out p)) return "no process "+Marshal.GetLastWin32Error();
  return WaitForSingleObject(p.p,ms)==0?"finished":"timed out"; } }
'@
$rest = ($args[1..($args.Count)] | Where-Object { $_ } | ForEach-Object { "`"$_`"" }) -join ' '
[H]::Run("`"$((Get-Command pwsh).Source)`" -NoProfile -File `"$($args[0])`" $rest", 120000)
