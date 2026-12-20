[CmdletBinding(DefaultParameterSetName = 'Build')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Build')]
    [switch] $Build,
    [Parameter(ParameterSetName = 'Build')]
    [string] $OutputDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [string] $Installer,
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [switch] $DisposableGuest
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$identifier = 'org.folderweave.desktop'

function Assert-X64Binary([string] $Path) {
    $file = [System.IO.File]::OpenRead($Path)
    $reader = [System.IO.BinaryReader]::new($file)
    try {
        if ($file.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) {
            throw "Missing MZ executable header: $Path"
        }
        $file.Position = 0x3C
        $header = $reader.ReadUInt32()
        if ($header -lt 64 -or $header -gt ($file.Length - 6)) {
            throw "Invalid PE header position: $Path"
        }
        $file.Position = $header
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "Expected an x64 PE application: $Path"
        }
    } finally {
        $reader.Dispose()
    }
}

function Build-Installer {
    if (-not $OutputDirectory) {
        $OutputDirectory = Join-Path $root 'target\installer'
    }
    $OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
    Push-Location -LiteralPath $root
    $previousOffline = $env:CARGO_NET_OFFLINE
    try {
        $env:CARGO_NET_OFFLINE = 'true'
        $metadataJson = & cargo metadata --offline --locked --no-deps --format-version 1
        if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
        $metadata = $metadataJson | ConvertFrom-Json
        $version = (Get-Content -Raw -LiteralPath 'desktop/package.json' | ConvertFrom-Json).version
        $name = "FolderWeave-${version}-windows-x64-setup.exe"
        $destination = Join-Path $OutputDirectory $name
        if (Test-Path -LiteralPath $destination) { throw "Installer already exists: $destination" }
        & pnpm --dir desktop tauri build --target x86_64-pc-windows-msvc --bundles nsis --ci --no-sign -- --locked
        if ($LASTEXITCODE -ne 0) { throw 'Tauri NSIS build failed.' }
        $release = Join-Path $metadata.target_directory 'x86_64-pc-windows-msvc\release'
        Assert-X64Binary (Join-Path $release 'folderweave.exe')
        $source = Join-Path $release "bundle\nsis\FolderWeave_${version}_x64-setup.exe"
        [void] [System.IO.Directory]::CreateDirectory($OutputDirectory)
        $temporary = Join-Path $OutputDirectory ('.setup-' + [guid]::NewGuid().ToString('N'))
        try {
            [System.IO.File]::Copy($source, $temporary, $false)
            [System.IO.File]::Move($temporary, $destination)
        } finally {
            if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
        }
        Get-FileHash -Algorithm SHA256 -LiteralPath $destination
    } finally {
        $env:CARGO_NET_OFFLINE = $previousOffline
        Pop-Location
    }
}

function Get-WebViewVersion {
    $clientId = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $keys = @(
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$clientId",
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$clientId",
        "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$clientId"
    )
    foreach ($key in $keys) {
        $client = Get-ItemProperty -Path $key -Name 'pv' -ErrorAction SilentlyContinue
        if ($client.pv -match '^\d+\.\d+\.\d+\.\d+$' -and $client.pv -ne '0.0.0.0') {
            return $client.pv
        }
    }
    throw 'Microsoft Edge WebView2 Runtime is missing. Record this failure; the package does not download a runtime.'
}

function Assert-Startup([System.Diagnostics.Process] $Process, [string] $Database) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        if ($Process.HasExited) {
            throw "The installed application exited during startup: $($Process.ExitCode)"
        }
        if (Test-Path -LiteralPath $Database -PathType Leaf) { return }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'The packaged frontend did not initialize an isolated workspace. Check the guest application event log.'
}

function Test-Installer {
    if (-not $DisposableGuest) { throw 'Use a disposable guest and test profile.' }
    $up = @(Get-NetAdapter | Where-Object Status -eq 'Up')
    if ($up.Count) { throw 'Disconnect guest network adapters before verification.' }
    $package = (Resolve-Path -LiteralPath $Installer).Path
    $localData = Join-Path $env:LOCALAPPDATA $identifier
    if (Test-Path -LiteralPath $localData) { throw 'The app data directory already exists. Start from a fresh guest profile.' }
    $userInstallKey = 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\FolderWeave'
    $installKeys = @(
        $userInstallKey,
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\FolderWeave',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\FolderWeave'
    )
    foreach ($key in $installKeys) {
        if (Test-Path -LiteralPath $key) { throw 'An existing installation was found. Start from a clean guest.' }
    }

    $scratch = Join-Path $root ('.local\installer\verify-windows-' + [guid]::NewGuid().ToString('N'))
    [void] [System.IO.Directory]::CreateDirectory($scratch)
    Start-Transcript -LiteralPath (Join-Path $scratch 'verify.log') | Out-Null
    try {
        $os = Get-CimInstance Win32_OperatingSystem
        Write-Host "$($os.Caption) $($os.Version) build $($os.BuildNumber)"
        Get-FileHash -Algorithm SHA256 -LiteralPath $package | Format-List
        $runtime = Get-WebViewVersion
        Write-Host "Microsoft Edge WebView2 Runtime $runtime"
        $install = Join-Path $scratch 'Installed App'
        # NSIS requires the unquoted /D= argument at the end, including any spaces.
        $setup = Start-Process -FilePath $package -ArgumentList "/S /D=$install" -PassThru -Wait
        if ($setup.ExitCode -ne 0) { throw "NSIS installation failed: $($setup.ExitCode)" }
        $application = Join-Path $install 'folderweave.exe'
        Assert-X64Binary $application
        $registered = Get-ItemProperty -LiteralPath $userInstallKey -Name 'InstallLocation'
        if ($registered.InstallLocation.Trim('"') -ne $install) {
            throw 'NSIS registered an unexpected installation path.'
        }
        $database = Join-Path $localData 'workspaces.db'
        $inputName = '{0}{1} {2}{3} {4} 64' -f [char]0x79BB, [char]0x7EBF, [char]0x6837, [char]0x673A, [char]0x00E9
        $app = Start-Process -FilePath $application -WorkingDirectory $scratch -PassThru
        try {
            Assert-Startup $app $database
            Write-Host "In the app, create a workspace named [$inputName] and exit the app."
            $app.WaitForExit()
            if ($app.ExitCode -ne 0) { throw "Application exited with code $($app.ExitCode)." }
            $app = Start-Process -FilePath $application -WorkingDirectory $scratch -PassThru
            Assert-Startup $app $database
            if ((Read-Host "Confirm that [$inputName] is the active workspace after restart (type yes)") -cne 'yes') {
                throw 'Workspace input was not confirmed.'
            }
            Write-Host 'Offline launch and interactive input verified on Windows x64.'
        } finally {
            if ($app -and -not $app.HasExited) {
                if ($app.CloseMainWindow()) { [void] $app.WaitForExit(5000) }
                if (-not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
            }
        }
    } finally {
        Stop-Transcript | Out-Null
        Write-Host "Verification logs: $scratch"
    }
}

if ($env:OS -ne 'Windows_NT' -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or $env:PROCESSOR_ARCHITEW6432) {
    throw 'Run this script from a native x64 PowerShell process on Windows x64.'
}
# Windows on Arm reports AMD64 to emulated x64 programs. CIM exposes the guest CPU.
$cpu = Get-CimInstance Win32_Processor
if (@($cpu).Count -eq 0 -or @($cpu | Where-Object Architecture -ne 9).Count) {
    throw 'A Windows x64 processor is required.'
}

if ($Build) { Build-Installer } else { Test-Installer }
