# Installiert Rigly auf dem Testrechner, startet es, macht ein Bildschirmfoto und spielt ein Update durch.
$ErrorActionPreference = 'Stop'
$exe = "$env:ProgramFiles\Rigly\Rigly.exe"
$log = "$env:LOCALAPPDATA\Rigly\rigly.log"
function Foto($n) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object Drawing.Bitmap $b.Width, $b.Height
  $g = [Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size); $i.Save("$PWD\$n.png")
}
function Warte($was, $sek, $test) { for ($k = 0; $k -lt $sek * 2; $k++) { if (& $test) { return }; Start-Sleep -Milliseconds 500 }; if (Test-Path $log) { Get-Content $log -Encoding UTF8 }; throw "Zeit abgelaufen: $was" }
$p = Start-Process .\Rigly-Setup.exe '/S' -Wait -PassThru
if ($p.ExitCode -ne 0 -or -not (Test-Path $exe)) { throw "Installation fehlgeschlagen ($($p.ExitCode))" }
Remove-Item $log -ErrorAction SilentlyContinue
$r = Start-Process $exe -PassThru
Warte 'Fenster' 60 { (Test-Path $log) -and (Select-String -Path $log -Pattern 'Fenster offen' -Quiet) }
Start-Sleep 8
if (-not (Get-Process Rigly -ErrorAction SilentlyContinue)) { Get-Content $log -Encoding UTF8; throw 'Rigly hat sich beendet' }
Foto 'start'
"--- Standbild ueber das Tastenkuerzel, Rigly minimiert"
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int b, int c, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  public struct R { public int l, t, r, b; }
}
'@
function Groesse { $q = New-Object U+R; [void][U]::GetWindowRect($rf, [ref]$q); "$($q.r - $q.l)x$($q.b - $q.t)" }
$rf = [U]::FindWindow([NullString]::Value, 'Rigly')
$vorher = Groesse
$c = Start-Process charmap.exe -PassThru
Start-Sleep 3
[void][U]::SetWindowPos($c.MainWindowHandle, [IntPtr](-1), 100, 100, 0, 0, 1)
[void][U]::ShowWindow($rf, 6)
Start-Sleep 2
if (-not [U]::IsIconic($rf)) { throw 'Rigly laesst sich nicht minimieren' }
foreach ($t in 0x11, 0x10, 0x4A) { [U]::keybd_event($t, 0, 0, [UIntPtr]::Zero) }
foreach ($t in 0x4A, 0x10, 0x11) { [U]::keybd_event($t, 0, 2, [UIntPtr]::Zero) }
Warte 'Standbild' 10 { [U]::FindWindow('RiglyStandbild', [NullString]::Value) -ne [IntPtr]::Zero }
$c.Kill(); Start-Sleep 2
$sb = [U]::FindWindow('RiglyStandbild', [NullString]::Value)
[void][U]::PostMessage($sb, 0x200, [IntPtr]0, [IntPtr]((115 -shl 16) -bor 200)); Start-Sleep 1
Foto 'standbild'
[void][U]::PostMessage($sb, 0x202, [IntPtr]0, [IntPtr]((115 -shl 16) -bor 200))
Warte 'Rigly kommt nach vorn' 10 { -not [U]::IsIconic($rf) }
Start-Sleep 3
Foto 'jagdmenue'
"Rigly vorher $vorher, Menue $(Groesse)"
if ((Groesse) -eq $vorher) { throw 'Das Menue des Jagdmodus ist nicht erschienen' }
[void][U]::PostMessage($rf, 0x100, [IntPtr]0x1B, [IntPtr]0x00010001); [void][U]::PostMessage($rf, 0x101, [IntPtr]0x1B, [IntPtr]0x00010001)
Start-Sleep 3
"Nach Esc: $(Groesse), minimiert $([U]::IsIconic($rf))"
[void][U]::ShowWindow($rf, 9); Start-Sleep 2
Foto 'nach-jagd'
if ((Groesse) -ne $vorher) { throw "Fenster hat danach die falsche Groesse: $(Groesse)" }
"Sensor-Modul laeuft: $([bool](Get-Process RiglySensoren -ErrorAction SilentlyContinue))"
"--- Update bei laufendem Programm"
$alt = (Get-Process Rigly).Id
$s = Start-Process .\Rigly-Setup.exe '/S', '/UPDATE' -PassThru
Start-Sleep 3
if ($s.HasExited) { throw 'Installer hat nicht auf Rigly gewartet' }
Get-Process Rigly | ForEach-Object { [void]$_.CloseMainWindow() }
Warte 'Neustart nach Update' 60 { @(Get-Process Rigly -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $alt }).Count -gt 0 -and $s.HasExited }
Start-Sleep 8
Foto 'nach-update'
Get-Process Rigly | ForEach-Object { [void]$_.CloseMainWindow() }
Warte 'Beenden vor Aufgabe' 20 { -not (Get-Process Rigly, RiglySensoren -ErrorAction SilentlyContinue) }
"--- Start ohne Nachfrage"
$lnk = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Rigly.lnk"
function Ziel { (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath }
$p = Start-Process $exe '--ohne-nachfrage=an' -Wait -PassThru
if ($p.ExitCode -ne 0) { Get-Content $log -Encoding UTF8; throw 'Aufgabe nicht angelegt' }
$a = Get-ScheduledTask 'Rigly ohne Nachfrage'
"Aufgabe: $($a.Principal.UserId) $($a.Principal.RunLevel) $($a.Settings.ExecutionTimeLimit) Akku-Stopp $($a.Settings.StopIfGoingOnBatteries)"
if ($a.Principal.RunLevel -ne 'Highest' -or (Ziel) -notlike '*schtasks.exe') { throw "Aufgabe oder Verknuepfung falsch: $(Ziel)" }
Start-Process $lnk
Warte 'Start ueber die Verknuepfung' 60 { [bool](Get-Process Rigly -ErrorAction SilentlyContinue) }
Start-Sleep 6
"Prioritaet: $((Get-Process Rigly).PriorityClass)"
Foto 'ohne-nachfrage'
Get-Process Rigly | ForEach-Object { [void]$_.CloseMainWindow() }
Warte 'Beenden nach Aufgabe' 20 { -not (Get-Process Rigly, RiglySensoren -ErrorAction SilentlyContinue) }
Start-Process .\Rigly-Setup.exe '/S' -Wait
if ((Ziel) -notlike '*schtasks.exe') { throw 'Update hat den Start ohne Nachfrage abgeschaltet' }
$p = Start-Process $exe '--ohne-nachfrage=aus' -Wait -PassThru
if ($p.ExitCode -ne 0 -or (Ziel) -ne $exe -or (Get-ScheduledTask 'Rigly ohne Nachfrage' -ErrorAction SilentlyContinue)) { throw "Ausschalten klappt nicht: $(Ziel)" }
$p = Start-Process $exe '--ohne-nachfrage=an' -Wait -PassThru
Warte 'Beenden' 20 { -not (Get-Process Rigly, RiglySensoren -ErrorAction SilentlyContinue) }
"--- Protokoll"
Get-Content $log -Encoding UTF8
if (Select-String -Path $log -Pattern 'ABSTURZ' -Quiet) { throw 'Absturz im Protokoll' }
"--- Deinstallieren"
Start-Process "$env:ProgramFiles\Rigly\Deinstallieren.exe" '/S' -Wait
Warte 'Deinstallation' 30 { -not (Test-Path $exe) }
if (Get-ScheduledTask 'Rigly ohne Nachfrage' -ErrorAction SilentlyContinue) { throw 'Aufgabe bleibt nach dem Deinstallieren uebrig' }
'Alles in Ordnung'
