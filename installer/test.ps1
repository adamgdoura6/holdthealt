# Installs HoldTheAlt the way a user would, on a machine that can be thrown away (GitHub's).
$ErrorActionPreference = "Stop"
$setup = (Get-Item dist/HoldTheAlt-Setup-*.exe).FullName
$folder = "$env:LOCALAPPDATA/Programs/HoldTheAlt"
$log = "$env:LOCALAPPDATA/HoldTheAlt/holdthealt.log"
$run = "HKCU:/Software/Microsoft/Windows/CurrentVersion/Run"

function Install {
    $p = Start-Process $setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -PassThru
    if (-not $p.WaitForExit(90000)) { throw "The installer did not finish" }
    if ($p.ExitCode) { throw "The installer failed with code $($p.ExitCode)" }
}
function Entry { (Get-ItemProperty $run).HoldTheAlt }
function Start-App {
    Remove-Item $log -ErrorAction Ignore
    $app = Start-Process "$folder/HoldTheAlt.exe" -PassThru
    for ($i = 0; $i -lt 30 -and -not $app.HasExited; $i++) {
        if ((Test-Path $log) -and (Select-String -Quiet "model loaded" $log)) { break }
        Start-Sleep 1
    }
    Start-Sleep 2
    # Out-Host, or the lines would become part of what this function returns.
    if (Test-Path $log) { Get-Content $log | Out-Host }
    if ($app.HasExited) { throw "The app stopped by itself with code $($app.ExitCode)" }
    if (-not (Test-Path $log) -or -not (Select-String -Quiet "model loaded" $log)) { throw "The model did not load" }
    if (Select-String -Quiet "keyboard hook failed" $log) { throw "The keyboard hook failed" }
    $app
}

Install
if ((Entry) -ne "`"$((Resolve-Path $folder).Path)\HoldTheAlt.exe`"") { throw "Starts with Windows: $(Entry)" }
$app = Start-App
"Installed and started"

# The user switched this off in the tray menu. An update must not switch it on again.
Remove-ItemProperty $run HoldTheAlt
Install
if (-not $app.WaitForExit(5000)) { throw "The old copy still runs after an update" }
if (Entry) { throw "The update switched on starting with Windows" }
$app = Start-App
"Updated while running"

$p = Start-Process "$folder/unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -PassThru
if (-not $p.WaitForExit(60000)) { throw "The uninstaller did not finish" }
Start-Sleep 3
if (-not $app.HasExited) { throw "The app still runs after uninstalling" }
if (Test-Path "$folder/HoldTheAlt.exe") { throw "Files were left behind" }
"Uninstalled"
