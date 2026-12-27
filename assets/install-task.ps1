# Installs task.exe with the installer of taskwarrior-powershell, which also adds it to the user's
# PATH, unless a task.exe is on the PATH already. Run by the Windows app at its start.
# That of a new terminal. The app's own may be from before an installation.
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' +
    [Environment]::GetEnvironmentVariable('Path', 'User')
if (-not (Get-Command task.exe -CommandType Application -ErrorAction SilentlyContinue)) {
    Invoke-RestMethod 'https://raw.githubusercontent.com/Jaeyong-Cho/taskwarrior-powershell/release/install.ps1' | Invoke-Expression
}
