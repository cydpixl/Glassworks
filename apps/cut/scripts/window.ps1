# Checks the real windows on an invisible desktop. Run it through Stow's scripts\hidden.ps1:
#   hidden.ps1 window.ps1 <scratch folder with photos\ in it> <cut.exe>. Results: live.txt in that folder.
param($S,$exe)
Start-Transcript "$S/tr.txt" | Out-Null; $env:CUT_DATA="$S/prof"; $env:CUT_LOG="$S/live.log"
Add-Type @'
using System;using System.Text;using System.Runtime.InteropServices;
public class W{ public delegate bool E(IntPtr h,IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(E e,IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("kernel32.dll")] public static extern void Sleep(int n);
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint f);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h,ref P q);
public struct P{public int x,y;}
public struct R{public int l,t,r,b;}
public static IntPtr Find(uint pid){IntPtr f=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var s=new StringBuilder(64);GetClassNameW(h,s,64);if(p==pid&&s.ToString()=="Cut.Window"){f=h;return false;}return true;},IntPtr.Zero);return f;}
public static IntPtr XY(int x,int y){return (IntPtr)((y<<16)|(x&0xffff));}
public static void Click(IntPtr h,int x,int y){PostMessageW(h,0x200,IntPtr.Zero,XY(x,y));Sleep(80);PostMessageW(h,0x201,(IntPtr)1,XY(x,y));Sleep(60);PostMessageW(h,0x202,IntPtr.Zero,XY(x,y));}
}
'@
[W]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
Add-Type -AssemblyName System.Drawing
function Shot($h,$f){ $r=New-Object W+R; [W]::GetWindowRect($h,[ref]$r)|Out-Null; $b=New-Object Drawing.Bitmap ($r.r-$r.l),($r.b-$r.t); $g=[Drawing.Graphics]::FromImage($b); $d=$g.GetHdc(); [W]::PrintWindow($h,$d,2)|Out-Null; $g.ReleaseHdc($d); $b.Save($f) }
function Say($line){ Add-Content "$S/live.txt" $line }
function Size($h){ $r=New-Object W+R; [W]::GetWindowRect($h,[ref]$r)|Out-Null; "$($r.r-$r.l)x$($r.b-$r.t) at $($r.l),$($r.t)" }
function Run($a,$name){
  $t=[Diagnostics.Stopwatch]::StartNew(); $p=if($a){Start-Process $exe $a -PassThru}else{Start-Process $exe -PassThru}; $null=$p.Handle
  $h=[IntPtr]::Zero; while($h -eq [IntPtr]::Zero -and $t.ElapsedMilliseconds -lt 9000){ $h=[W]::Find($p.Id); Start-Sleep -Milliseconds 5 }
  Say "$name window after $($t.ElapsedMilliseconds) ms, $(Size $h)"
  Start-Sleep -Milliseconds 1500; Shot $h "$S/live-$name.png"
  $r=New-Object W+R; [W]::GetWindowRect($h,[ref]$r)|Out-Null
  $hit={param($x,$y) [int][W]::SendMessageW($h,0x84,[IntPtr]::Zero,[W]::XY($x,$y))}
  Say "corner hit $(& $hit ($r.r-1) $r.t) (1=client) min $(& $hit ($r.r-110) $r.t) middle top $(& $hit ([int](($r.l+$r.r)/2)) ($r.t+30)) (2=caption) top edge $(& $hit ([int](($r.l+$r.r)/2)) ($r.t+1)) (12) right edge $(& $hit ($r.r-1) ($r.t+300)) (11)"
  $w=$r.r-$r.l; [W]::SetForegroundWindow($h)|Out-Null
  [W]::Click($h,$w-60,1); Start-Sleep -Milliseconds 700; Say "maximised $([W]::IsZoomed($h)) $(Size $h)"
  $r2=New-Object W+R; [W]::GetWindowRect($h,[ref]$r2)|Out-Null; $w2=$r2.r-$r2.l
  if($name -eq 'view'){ foreach($k in 0x27,0x27){ [W]::PostMessageW($h,0x100,[IntPtr]$k,[IntPtr]::Zero)|Out-Null; Start-Sleep -Milliseconds 700 }
    Shot $h "$S/live-max.png"
    [W]::PostMessageW($h,0x100,[IntPtr]0x7A,[IntPtr]::Zero)|Out-Null; Start-Sleep -Milliseconds 500; Say "full $(Size $h)"
    [W]::PostMessageW($h,0x100,[IntPtr]0x7A,[IntPtr]::Zero)|Out-Null; Start-Sleep -Milliseconds 500; Say "back $(Size $h) $([W]::IsZoomed($h))" }
  $c0=$p.TotalProcessorTime.TotalMilliseconds; [W]::PostMessageW($h,0x2A3,[IntPtr]::Zero,[IntPtr]::Zero)|Out-Null; Start-Sleep 4; $p.Refresh(); $c1=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 4; $p.Refresh()
  Say "cpu while settling $($c1-$c0) ms, at rest $($p.TotalProcessorTime.TotalMilliseconds-$c1) ms per 4 s, $([int]($p.WorkingSet64/1MB)) MB"
  $q=New-Object W+P; $q.x=[Math]::Min($r2.r-1,1919); $q.y=[Math]::Max($r2.t,0); Say "corner $($q.x),$($q.y) hit $(& $hit $q.x $q.y), buttons $(& $hit ($q.x-1) 0) $(& $hit ($q.x-45) 37) $(& $hit ($q.x-70) 0) $(& $hit ($q.x-137) 0) all want 1; left of them $(& $hit ($q.x-139) 0) want 2"; [W]::ScreenToClient($h,[ref]$q)|Out-Null; Say "client $($q.x),$($q.y)"
  [W]::Click($h,$q.x,$q.y); Start-Sleep -Milliseconds 800; Say "closed by the corner: $(-not [W]::IsWindow($h)), process ended: $($p.HasExited) with $($p.ExitCode)"
  if(-not $p.HasExited){ $p.Kill() }
}
Remove-Item "$S/live.txt" -EA 0
# opening and closing again and again, at awkward moments: every one has to end with 0
function Close-Often {
  $bad=0; foreach($i in 1..12){ $p=Start-Process $exe "`"$S/photos/Holiday 2.jpg`"" -PassThru; $null=$p.Handle; $t=[Diagnostics.Stopwatch]::StartNew(); $h=[IntPtr]::Zero
    while($h -eq [IntPtr]::Zero -and $t.ElapsedMilliseconds -lt 9000){ $h=[W]::Find($p.Id); Start-Sleep -Milliseconds 5 }
    Start-Sleep -Milliseconds (40*$i); [W]::PostMessageW($h,0x10,[IntPtr]::Zero,[IntPtr]::Zero)|Out-Null
    if(-not $p.WaitForExit(4000) -or $p.ExitCode -ne 0){ $bad++; Say "close $i ended with $($p.ExitCode)" } }
  Say "closed 12 times, $bad badly"
}
try { Close-Often; Run "`"$S/photos/Holiday 2.jpg`"" 'view'; Run $null 'lib' } catch { Say "error $_" }
