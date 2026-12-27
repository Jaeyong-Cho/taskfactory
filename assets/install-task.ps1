# Installs task.exe with the installer of taskwarrior-powershell, which also adds it to the user's
# PATH, unless a task.exe is on the PATH already. Run by the Windows app at its start.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try {
    # That of a new terminal. The app's own may be from before an installation.
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' +
        [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not (Get-Command task.exe -CommandType Application -ErrorAction SilentlyContinue)) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        Invoke-RestMethod 'https://raw.githubusercontent.com/Jaeyong-Cho/taskwarrior-powershell/release/install.ps1' | Invoke-Expression
    }
}
catch {
    # On one line, since the app shows the last one.
    [Console]::Error.WriteLine(($_.Exception.Message -replace '\s+', ' '))
    exit 1
}
