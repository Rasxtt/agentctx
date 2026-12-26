# Installs, upgrades and uninstalls the built installer. Meant for a disposable CI machine.
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

function Assert($Condition, $Message) {
    if (-not $Condition) { throw "FAIL: $Message" }
    Write-Host "ok: $Message"
}
function Get-RawPath {
    (Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames')
}
function Invoke-Checked($File) {
    $p = Start-Process $File -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
    Assert ($p.ExitCode -eq 0) "$(Split-Path $File -Leaf) exits with 0"
}

$setup = Resolve-Path 'dist\AgentCTX-Setup-x64.exe'
$app = "$env:LOCALAPPDATA\Programs\AgentCTX"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\AgentCTX.lnk"

# An unexpanded variable in PATH must survive install and uninstall.
$before = '%USERPROFILE%\agentctx-test;C:\agentctx-other'
Set-ItemProperty 'HKCU:\Environment' Path $before -Type ExpandString

Invoke-Checked $setup
Assert ((& "$app\agentctx.exe" --version) -eq "agentctx $Version") 'installed CLI reports the right version'
& "$app\agentctx.exe" list
Assert ($LASTEXITCODE -eq 0) 'agentctx list runs'
Assert ((Get-Item "$app\agentctx-gui.exe").VersionInfo.ProductName -eq 'AgentCTX') 'GUI has version metadata'
Assert (Test-Path $shortcut) 'Start Menu shortcut exists'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
Assert ($link.WorkingDirectory -eq $env:USERPROFILE) 'shortcut starts in the user folder'
Assert ((Get-RawPath) -eq "$before;$app") 'PATH gained the install folder'

Invoke-Checked $setup
Assert ((Get-RawPath) -eq "$before;$app") 'reinstalling does not duplicate the PATH entry'

Invoke-Checked "$app\unins000.exe"
# The uninstaller finishes from a temporary copy of itself.
for ($i = 0; $i -lt 30 -and (Test-Path $app); $i++) { Start-Sleep 1 }
Assert (-not (Test-Path $app)) 'program folder removed'
Assert (-not (Test-Path $shortcut)) 'shortcut removed'
Assert ((Get-RawPath) -eq $before) 'PATH restored exactly'
