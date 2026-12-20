# Loaded only in the PowerShell process owned by this tab.
if ($env:PIPSHELL_START) {
    Set-Location -LiteralPath $env:PIPSHELL_START -ErrorAction SilentlyContinue
}
$global:PipShellFile = $env:PIPSHELL_LOCATION
$env:PIPSHELL_LOCATION = $null
$env:PIPSHELL_START = $null
function global:prompt {
    $location = $executionContext.SessionState.Path.CurrentLocation
    $path = $location.Path
    if ($location.Provider.Name -eq 'FileSystem' -and $path -ne $global:PipShellLast) {
        try {
            [IO.File]::WriteAllText($global:PipShellFile, $path)
            $global:PipShellLast = $path
        } catch {}
    }
    if ($path -match '^([^\\]+:\\|\\\\[^\\]+\\[^\\]+\\)(?:[^\\]+\\)+([^\\]+\\[^\\]+)$') {
        $path = $Matches[1] + [char]0x2026 + '\' + $Matches[2]
    }
    # Mark the prompt terminator so PipShell can distinguish it from program output.
    $esc = [char]27
    $path + $esc + '[38;2;220;227;238m>' + $esc + '[0m '
}
Clear-Host
