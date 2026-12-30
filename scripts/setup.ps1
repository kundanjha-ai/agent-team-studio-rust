# One-click setup for Windows 10/11 (run it through setup.bat). Installs only what is missing, so it is safe to run again.
param([switch]$NoLaunch)   # NoLaunch: no desktop shortcut and don't start the app (for testing this script)
$App = Split-Path $PSScriptRoot   # the app folder: this script is in its scripts folder
Set-Location $App
$wv = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$exe = Join-Path $App 'target\release\agent-team-studio.exe'

function Update-Path {   # see programs installed a moment ago, without reopening the window
    $env:Path = (@([Environment]::GetEnvironmentVariable('Path', 'Machine'), [Environment]::GetEnvironmentVariable('Path', 'User'),
        "$env:LOCALAPPDATA\Microsoft\WinGet\Links", "$env:USERPROFILE\.local\bin", "$env:USERPROFILE\.cargo\bin") -join ';')
}
function Stop-Setup($why) { Write-Host "`nSetup stopped: $why" -ForegroundColor Red; exit 1 }
function Install-App($id, $name, $url, $more) {
    Write-Host "  Installing $name (Windows may ask for permission)..."
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        Write-Host "  This PC has no winget, so install $name yourself from $url and run setup.bat again." -ForegroundColor Yellow
        return
    }
    $extra = @(if ($more) { '--override', $more })
    winget install --id $id -e --source winget --silent --accept-package-agreements --accept-source-agreements @extra | Out-Host
    Update-Path
}
function Find-Python {   # 64-bit 3.12 or 3.13 that really runs (the Microsoft Store "python" is only a link to the Store)
    $test = "import sys; sys.exit(0 if (3,12) <= sys.version_info[:2] <= (3,13) and sys.maxsize > 2**32 else 1)"
    $tries = @(foreach ($v in '3.12', '3.13') { , @('py', "-$v") }) +
        @(, @("$env:LOCALAPPDATA\Programs\Python\Python312\python.exe")) + @(, @('python'))
    foreach ($t in $tries) {
        if (-not (Get-Command $t[0] -ErrorAction SilentlyContinue)) { continue }
        $extra = @($t | Select-Object -Skip 1)
        & $t[0] @extra -c $test 2>$null | Out-Null
        if ($LASTEXITCODE -eq 0) { return (& $t[0] @extra -c "import sys; print(sys.executable)") }
    }
}
function Test-WebView {
    foreach ($k in "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$wv", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$wv") {
        $v = (Get-ItemProperty $k -ErrorAction SilentlyContinue).pv
        if ($v -and $v -ne '0.0.0.0') { return $true }
    }
    return $false
}

function Test-Compiler {   # Rust on Windows links with Microsoft's C++ tools
    $w = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    return (Test-Path $w) -and [bool](& $w -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
}

Write-Host "Agent Team Studio setup" -ForegroundColor Cyan
Write-Host "Installs what is missing: Git, Claude Code, Microsoft WebView2, and Rust with Microsoft's C++ build tools (several GB)"
Write-Host "to build the program. Python 3.12 is only for the skill scanner."
Write-Host "Going on means you accept those programs' licences. To stop, close this window.`n"
if ([Environment]::OSVersion.Version.Major -lt 10 -or -not [Environment]::Is64BitOperatingSystem) { Stop-Setup "it needs 64-bit Windows 10 or 11." }
Update-Path

Write-Host "[1/6] Git (the agents' command line)"
if (-not (Get-Command git -ErrorAction SilentlyContinue)) { Install-App 'Git.Git' 'Git' 'https://git-scm.com/download/win' }
if (Get-Command git -ErrorAction SilentlyContinue) { Write-Host "  OK" }
else { Write-Host "  Not installed. The app starts, but agents may not be able to run commands." -ForegroundColor Yellow }

Write-Host "[2/6] Claude Code"
if (-not (Get-Command claude -ErrorAction SilentlyContinue)) { Install-App 'Anthropic.ClaudeCode' 'Claude Code' 'https://claude.com/claude-code' }
if (-not (Get-Command claude -ErrorAction SilentlyContinue)) { Stop-Setup "Claude Code is missing." }
Write-Host "  OK"

Write-Host "[3/6] WebView2 (draws the app window)"
if (-not (Test-WebView)) { Install-App 'Microsoft.EdgeWebView2Runtime' 'Microsoft WebView2' 'https://developer.microsoft.com/microsoft-edge/webview2/' }
if (Test-WebView) { Write-Host "  OK" }
else { Write-Host "  Not found. If no window opens, run: start.bat --browser" -ForegroundColor Yellow }

Write-Host "[4/6] The program (a few minutes the first time)"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Install-App 'Rustlang.Rustup' 'Rust' 'https://rustup.rs' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Stop-Setup "Rust is missing." }
function Test-Rust {   # new enough to build this?
    $min = [version][regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^rust-version = "([\d.]+)"').Groups[1].Value
    return ("$(cargo --version)" -match '^cargo (\d+\.\d+)') -and ([version]$Matches[1] -ge $min)
}
if (-not (Test-Rust) -and (Get-Command rustup -ErrorAction SilentlyContinue)) {
    Write-Host "  Updating Rust..."
    rustup toolchain install stable --profile minimal
    $env:RUSTUP_TOOLCHAIN = 'stable'   # only for this build: your own default stays as it is
}
if (-not (Test-Compiler)) {
    Install-App 'Microsoft.VisualStudio.2022.BuildTools' "Microsoft's C++ build tools" 'https://visualstudio.microsoft.com/visual-cpp-build-tools/' `
        '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
}
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { Stop-Setup "the program could not be built (see the message above). If the Studio is open, close it first." }
Write-Host "  OK"

Write-Host "[5/6] Skill scanner (NVIDIA SkillSpector: checks every skill before it is added; a separate Python program)"
$ok = $false
$py = Find-Python
if (-not $py) { Install-App 'Python.Python.3.12' 'Python 3.12' 'https://www.python.org/downloads/release/python-31210/'; $py = Find-Python }
if ($py) {
    $spy = Join-Path $App '.scanner\Scripts\python.exe'
    $works = $false   # one copied from another PC doesn't run here: make it again
    if (Test-Path $spy) { & $spy -c "import sys" 2>$null | Out-Null; $works = $LASTEXITCODE -eq 0 }
    if (-not $works) { & $py -m venv --clear .scanner }
    & $spy -m pip install --disable-pip-version-check -q "skillspector>=2.14"
    & $spy -m pip show -q skillspector 2>$null | Out-Null
    $ok = $LASTEXITCODE -eq 0
}
if ($ok) { Write-Host "  OK" }
else { Write-Host "  Not installed (it needs Python 3.12 or 3.13). The app works, but can't add skills or build teams until it is." -ForegroundColor Yellow }

Write-Host "[6/6] Sign in to Claude"
claude auth status 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host "  Your browser opens: sign in with your own Claude account."
    claude auth login
    claude auth status 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { Stop-Setup "not signed in to Claude yet. Run setup.bat again to retry." }
}
Write-Host "  OK"

if (-not $NoLaunch) {
    # its own name, so the shortcut of the Python Studio stays
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Desktop')) 'Agent Team Studio (Rust).lnk'))
    $s.TargetPath = $exe
    $s.WorkingDirectory = $App
    $s.Save()
    Start-Process $exe -WorkingDirectory $App
    Write-Host "`nSetup done. The app is starting. Next time, use 'Agent Team Studio (Rust)' on your desktop." -ForegroundColor Green
} else { Write-Host "`nSetup done." -ForegroundColor Green }
exit 0
