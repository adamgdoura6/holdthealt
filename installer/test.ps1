# Installs HoldTheAlt the way a user would, on a machine that can be thrown away (GitHub's).
$ErrorActionPreference = "Stop"
$setup = (Get-Item dist/HoldTheAlt-Setup.exe).FullName
$folder = "$env:LOCALAPPDATA/Programs/HoldTheAlt"
$log = "$env:LOCALAPPDATA/HoldTheAlt/holdthealt.log"
$run = "HKCU:/Software/Microsoft/Windows/CurrentVersion/Run"

function Install {
    $p = Start-Process $setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -PassThru
    if (-not $p.WaitForExit(90000)) { throw "The installer did not finish" }
    if ($p.ExitCode) { throw "The installer failed with code $($p.ExitCode)" }
}
function Entry { (Get-ItemProperty $run).HoldTheAlt }
function Settings-Open($app) {
    $app.Refresh()
    $app.MainWindowHandle -ne 0
}
function Save-Screen($name) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $size.Width, $size.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
    New-Item -ItemType Directory -Force screens | Out-Null
    $picture.Save("$PWD/screens/$name.png")
}
function Press($keys) {
    (New-Object -ComObject WScript.Shell).SendKeys($keys)
    Start-Sleep 2
}
function Start-App([string[]]$options = @("--background")) {
    Remove-Item $log -ErrorAction Ignore
    $app = Start-Process "$folder/HoldTheAlt.exe" -ArgumentList $options -PassThru
    for ($i = 0; $i -lt 30 -and -not $app.HasExited; $i++) {
        if ((Test-Path $log) -and (Select-String -Quiet "model loaded" $log)) { break }
        Start-Sleep 1
    }
    Start-Sleep 4
    # Out-Host, or the lines would become part of what this function returns.
    if (Test-Path $log) { Get-Content $log | Out-Host }
    if ($app.HasExited) { throw "The app stopped by itself with code $($app.ExitCode)" }
    if (-not (Test-Path $log) -or -not (Select-String -Quiet "model loaded" $log)) { throw "The model did not load" }
    if (Select-String -Quiet "keyboard hook failed" $log) { throw "The keyboard hook failed" }
    $app
}

Install
if ((Entry) -ne "`"$((Resolve-Path $folder).Path)\HoldTheAlt.exe`" --background") { throw "Starts with Windows: $(Entry)" }
$app = Start-App
"Installed and started"

if (Settings-Open $app) { throw "The settings opened although it was started in the background" }
$second = Start-Process "$folder/HoldTheAlt.exe" -PassThru
if (-not $second.WaitForExit(5000)) { throw "A second copy kept running" }
Start-Sleep 5
if (-not (Settings-Open $app)) { throw "Starting it again did not open the settings" }
Save-Screen settings
if (Select-String -Quiet "WebView2" $log) { throw "The settings page did not work" }
# The language button has the focus.
Press "{DOWN}"
Save-Screen languages
Press "{ESC}"
Press "{ESC}"
if ($app.HasExited) { throw "Closing the settings ended the app" }
if (Settings-Open $app) { throw "Esc did not close the settings" }
Press "^%h"
Start-Sleep 3
if (-not (Settings-Open $app)) { throw "Ctrl+Alt+H did not open the settings" }

# Pick Russian, which is included, with the keyboard, then switch the sounds off.
$settings = "$env:APPDATA/HoldTheAlt/settings.json"
Press "{DOWN}"
Press "russ"
Press "{ENTER}"
# Past the two language buttons, the microphone and the live words.
Press "{TAB}{TAB}{TAB}{TAB}{TAB} "
Save-Screen changed
Get-Content $settings | Out-Host
$saved = Get-Content $settings | ConvertFrom-Json
if ($saved.language -ne "ru" -or $saved.sounds) { throw "The changes were not saved" }
"Settings work"

# Without WebView2 there is a plain window instead.
Stop-Process $app
$env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = "C:\nowhere"
$app = Start-App @("--anything")
Remove-Item env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER
if (-not (Settings-Open $app)) { throw "No settings without WebView2" }
if (-not (Select-String -Quiet "no WebView2" $log)) { throw "WebView2 was used although it is not there" }
Save-Screen plain
Press "engl"
if ((Get-Content $settings | ConvertFrom-Json).language -ne "en") { throw "The plain window did not change the language" }
"Settings work without WebView2"

# The user switched this off in the tray menu. An update must not switch it on again.
Remove-ItemProperty $run HoldTheAlt
Install
if (-not $app.WaitForExit(5000)) { throw "The old copy still runs after an update" }
if (Entry) { throw "The update switched on starting with Windows" }
# As versions before 0.1.7 wrote it.
Set-ItemProperty $run HoldTheAlt "`"$((Resolve-Path $folder).Path)\HoldTheAlt.exe`""
$app = Start-App @("--anything")
if (-not (Settings-Open $app)) { throw "The settings did not open at the start" }
if (-not (Entry).EndsWith(" --background")) { throw "The old entry was not renewed: $(Entry)" }
"Updated while running"

$p = Start-Process "$folder/unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -PassThru
if (-not $p.WaitForExit(60000)) { throw "The uninstaller did not finish" }
Start-Sleep 3
if (-not $app.HasExited) { throw "The app still runs after uninstalling" }
if (Test-Path "$folder/HoldTheAlt.exe") { throw "Files were left behind" }
"Uninstalled"
