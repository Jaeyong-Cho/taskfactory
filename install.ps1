# Installs the latest taskfactory release for the current user, or updates it, without
# administrator rights. Run in PowerShell:
#   curl.exe -fsSL https://raw.githubusercontent.com/Jaeyong-Cho/taskfactory/release/install.ps1 | Out-String | iex

# One block, so that a download that is cut off runs nothing, and no name is left in the session.
& {
    param([string]$From)
    $ErrorActionPreference = 'Stop'

    $asset = 'taskfactory-windows-x64.exe'
    $directory = Join-Path $env:LOCALAPPDATA 'Programs\taskfactory'
    $program = Join-Path $directory 'taskfactory.exe'
    $new = Join-Path $directory 'taskfactory.new'
    $old = Join-Path $directory 'taskfactory.old'
    [void][IO.Directory]::CreateDirectory($directory)

    Write-Host 'Downloading taskfactory...'
    try {
        # What curl says goes into the message, which is then the one line of the failure.
        $said = curl.exe -fsSL --stderr - --speed-limit 1 --speed-time 60 -o $new "$From/$asset"
        if ($LASTEXITCODE -ne 0) { throw "The download failed, so nothing was installed. $said" }
        # Windows lets a running exe be renamed, not overwritten. One set aside earlier may still
        # run and keep its name.
        Remove-Item -Path (Join-Path $directory '*.old') -Force -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $old) { $old = Join-Path $directory "$([guid]::NewGuid()).old" }
        if (Test-Path -LiteralPath $program) { Move-Item -LiteralPath $program -Destination $old }
        Move-Item -LiteralPath $new -Destination $program
    }
    finally {
        if (-not (Test-Path -LiteralPath $program) -and (Test-Path -LiteralPath $old)) {
            Move-Item -LiteralPath $old -Destination $program
        }
        Remove-Item -LiteralPath $new -Force -ErrorAction SilentlyContinue
    }

    Write-Host "Installed $program"
    try {
        $link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\taskfactory.lnk'
        [void][IO.Directory]::CreateDirectory((Split-Path $link))
        $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
        $shortcut.TargetPath = $program
        $shortcut.Save()
        Write-Host 'Start it from the Start menu.'
    }
    catch {
        # The app is installed. The object cannot save some paths outside the ANSI code page.
        Write-Warning "No Start menu shortcut was made: $($_.Exception.Message)"
    }
} 'https://github.com/Jaeyong-Cho/taskfactory/releases/latest/download'
