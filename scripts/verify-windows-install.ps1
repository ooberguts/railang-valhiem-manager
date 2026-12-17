param([Parameter(Mandatory)][string]$Manager)

$ErrorActionPreference = 'Stop'
$Manager = (Resolve-Path -LiteralPath $Manager).Path

# PowerShell can return from a GUI executable before it writes its output.
# Keep the pipe open and check the actual process exit code on every call.
function Invoke-Manager {
  $start = [Diagnostics.ProcessStartInfo]::new($Manager)
  $start.UseShellExecute = $false
  $start.RedirectStandardOutput = $true
  foreach ($argument in $args) { $start.ArgumentList.Add($argument) }
  $process = [Diagnostics.Process]::Start($start)
  try {
    $output = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    if ($process.ExitCode -ne 0 -or [string]::IsNullOrWhiteSpace($output)) {
      throw "Manager $args exited with code $($process.ExitCode). Output was '$output'"
    }
    return $output
  } finally {
    $process.Dispose()
  }
}

$fixture = Join-Path $env:RUNNER_TEMP 'railang-valheim-fixture'
$cache = Join-Path $env:RUNNER_TEMP 'railang-packages'
New-Item -ItemType Directory -Path $fixture | Out-Null
New-Item -ItemType File -Path (Join-Path $fixture 'valheim.exe') | Out-Null
New-Item -ItemType Directory -Path $cache | Out-Null
$old = Join-Path $cache 'ValheimModding-JsonDotNET-13.0.4.zip'
Set-Content -LiteralPath $old -Value 'untouched'
Set-Content -LiteralPath (Join-Path $cache 'Fimbulsaga-ClientMods.zip') -Value 'untouched'
$first = Invoke-Manager install --game $fixture --packages $cache
$first
$expectedFiles = @(
  'winhttp.dll',
  'BepInEx/core/BepInEx.dll',
  'BepInEx/plugins/Jotunn/Jotunn.dll',
  'BepInEx/plugins/BetterArchery/BetterArchery.dll',
  'BepInEx/plugins/XPortal/XPortal.dll',
  'BepInEx/plugins/ValheimRAFT/DynamicLocations.dll',
  'BepInEx/plugins/ValheimRAFT/ValheimRAFT.dll',
  'BepInEx/plugins/WackyEpicMMOSystem/EpicMMOSystem.dll',
  'BepInEx/plugins/JsonDotNET/Newtonsoft.Json.dll',
  'BepInEx/plugins/CaptainSkillTree/CaptainSkillTree.dll',
  'BepInEx/plugins/EpicLoot/EpicLoot.dll',
  'BepInEx/plugins/QuickStackStore/QuickStackStore.dll',
  'BepInEx/plugins/Warfare/Warfare.dll',
  'BepInEx/plugins/Wizardry/Wizardry.dll',
  'BepInEx/config/TherzieTranslations/Warfare/Warfare.English-LatestUpToDate.yml',
  'BepInEx/config/TherzieTranslations/Wizardry/Wizardry.English-LatestUpToDate.yml'
)
foreach ($file in $expectedFiles) {
  if (!(Test-Path -LiteralPath (Join-Path $fixture $file) -PathType Leaf)) {
    throw "The fresh install is missing $file"
  }
}
if ($first -match 'Still needed:') {
  throw 'The definitive profile has missing packages'
}
$second = Invoke-Manager install --mod JsonDotNET --game $fixture --packages $cache
$second
if ($second -notmatch 'The available files are already in place\.') {
  throw 'The repeated install was expected to leave package files in place'
}
$versions = Invoke-Manager versions --mod JsonDotNET
if (!$versions.Contains('13.0.3 ')) { throw 'Expected an older Thunderstore version' }
Invoke-Manager target --mod JsonDotNET --version 13.0.3 --packages $cache
Invoke-Manager install --mod JsonDotNET --game $fixture --packages $cache
$down = Invoke-Manager check --game $fixture --packages $cache
if (!$down.Contains('JsonDotNET: installed 13.0.3 (verified package); target 13.0.3')) {
  throw 'The custom target was not installed'
}
Invoke-Manager target --mod JsonDotNET --version default --packages $cache
Invoke-Manager install --mod JsonDotNET --game $fixture --packages $cache
if ((Get-Content -LiteralPath $old) -ne 'untouched' -or
    (Get-Content -LiteralPath (Join-Path $cache 'Fimbulsaga-ClientMods.zip')) -ne 'untouched' -or
    @(Get-ChildItem -LiteralPath $cache -Recurse -Filter '*.zip').Count -ne 2 -or
    @(Get-ChildItem -LiteralPath $cache -Filter 'staging-*').Count -ne 0) {
  throw 'Expected old ZIPs to remain untouched and no new archives or staging folders'
}
# Reproduce a pre-existing Thunderstore copy alongside the managed DLL.
$legacy = 'BepInEx/plugins/WackyMole-WackyEpicMMOSystem'
$duplicate = Join-Path $fixture "$legacy/EpicMMOSystem.dll"
$settings = Join-Path $fixture "$legacy/settings.json"
$managed = Join-Path $fixture 'BepInEx/plugins/WackyEpicMMOSystem/EpicMMOSystem.dll'
$before = (Get-FileHash -LiteralPath $managed).Hash
New-Item -ItemType Directory -Path (Join-Path $fixture $legacy) | Out-Null
Set-Content -LiteralPath $duplicate -Value 'old plugin'
Set-Content -LiteralPath $settings -Value '{}'
$repair = Invoke-Manager install --mod WackyEpicMMOSystem --game $fixture --packages $cache
$repair
$saved = @(Get-ChildItem -Path "$cache/backups/*/$legacy/EpicMMOSystem.dll" -File)
if ((Test-Path -LiteralPath $duplicate) -or $saved.Count -ne 1 -or
    (Get-Content -LiteralPath $saved[0].FullName) -ne 'old plugin' -or
    (Get-Content -LiteralPath $settings) -ne '{}' -or
    (Get-FileHash -LiteralPath $managed).Hash -ne $before) {
  throw 'Duplicate cleanup must back up only the old plugin and preserve settings and the managed DLL'
}
$warfare = Join-Path $fixture 'BepInEx/plugins/Warfare/Warfare.dll'
$wizardry = Join-Path $fixture 'BepInEx/plugins/Wizardry/Wizardry.dll'
Remove-Item -LiteralPath $warfare, $wizardry
$one = Invoke-Manager install --mod Warfare --game $fixture --packages $cache
$one
if (!(Test-Path -LiteralPath $warfare) -or (Test-Path -LiteralPath $wizardry)) {
  throw 'A selected install must restore Warfare and leave Wizardry alone'
}
$status = Invoke-Manager check --game $fixture --packages $cache
foreach ($expected in @(
  'JsonDotNET: installed 13.0.4 (verified package); target 13.0.4',
  'Warfare: installed 1.9.6 (verified package); target 1.9.6',
  'Epic Loot: installed 0.16.2 (verified package); target 0.16.2',
  'Quick Stack Store Sort Trash Restock: installed 1.4.16 (verified package); target 1.4.16'
)) {
  if (!($status.Contains($expected))) {
    throw "The manager did not report: $expected"
  }
}
Write-Host 'Verified online installation, older target, reset to default, duplicate backup, selected repair and package versions.'
