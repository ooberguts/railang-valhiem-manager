$ErrorActionPreference = 'Stop'
$app = $env:RAILANG_UPDATE_CURRENT
$next = $env:RAILANG_UPDATE_FILE
$stage = [IO.Path]::GetDirectoryName($next)
$previous = [IO.Path]::Combine($stage, 'previous.exe')
$log = [IO.Path]::Combine([IO.Path]::GetDirectoryName($app), 'railang-update.log')
$relaunch = $env:RAILANG_UPDATE_RELAUNCH -eq '1'
$parentExited = $false
$launchAttempted = $false

try {
    $parent = Get-Process -Id ([int]$env:RAILANG_UPDATE_PARENT) -ErrorAction SilentlyContinue
    if ($parent) { $parent | Wait-Process -Timeout 45 -ErrorAction Stop }
    $parentExited = $true
    # Replace is atomic on the same volume and preserves the old executable as a backup.
    [IO.File]::Replace($next, $app, $previous)
    if ($relaunch) {
        try {
            $launchAttempted = $true
            Start-Process -FilePath $app -WindowStyle Normal
        } catch {
            # Keep the failed new binary in staging while atomically restoring the old one.
            [IO.File]::Replace($previous, $app, $next)
            $launchAttempted = $false
            throw
        }
    }
    # Cleanup errors must never trigger a second launch or undo an installed update.
    try {
        [IO.File]::WriteAllText($log, "Update installed at $([DateTime]::Now).")
        [IO.File]::Delete($previous)
        [IO.Directory]::Delete($stage)
    } catch {}
} catch {
    $failure = "Update could not finish. $($_.Exception.Message) Staging folder: $stage"
    try { [IO.File]::WriteAllText($log, $failure) } catch {}
    if ($relaunch -and $parentExited -and -not $launchAttempted -and [IO.File]::Exists($app)) {
        try { Start-Process -FilePath $app -WindowStyle Normal } catch {}
    }
    exit 1
}
