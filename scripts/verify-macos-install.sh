#!/bin/bash
set -euo pipefail

manager=${1:?Usage: verify-macos-install.sh path-to-manager}
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
export HOME="$fixture/Home"
game="$fixture/Steam Library/steamapps/common/Valheim"
cache="$fixture/Package Cache"
mkdir -p "$game/valheim.app/Contents/MacOS" "$cache" "$HOME/Downloads"
printf untouched > "$HOME/Downloads/Fimbulsaga-ClientMods.zip"
printf untouched > "$cache/ValheimModding-JsonDotNET-13.0.4.zip"
touch "$game/valheim.app/Contents/MacOS/Valheim"

"$manager" install --game "$game/valheim.app" --packages "$cache" | tee "$fixture/first.log"
if grep -q 'Still needed:' "$fixture/first.log"; then
    echo "The Mac install is missing packages" >&2
    exit 1
fi
for file in \
    'start_game_bepinex.sh' 'doorstop_libs/libdoorstop_x64.dylib' \
    'BepInEx/core/BepInEx.Preloader.dll' 'BepInEx/plugins/Jotunn/Jotunn.dll' \
    'BepInEx/plugins/BetterArchery/BetterArchery.dll' 'BepInEx/plugins/XPortal/XPortal.dll' \
    'BepInEx/plugins/ValheimRAFT/DynamicLocations.dll' 'BepInEx/plugins/ValheimRAFT/ValheimRAFT.dll' \
    'BepInEx/plugins/WackyEpicMMOSystem/EpicMMOSystem.dll' \
    'BepInEx/plugins/JsonDotNET/Newtonsoft.Json.dll' 'BepInEx/plugins/CaptainSkillTree/CaptainSkillTree.dll' \
    'BepInEx/plugins/EpicLoot/EpicLoot.dll' 'BepInEx/plugins/QuickStackStore/QuickStackStore.dll' \
    'BepInEx/plugins/Warfare/Warfare.dll' \
    'BepInEx/plugins/Wizardry/Wizardry.dll' \
    'BepInEx/config/TherzieTranslations/Warfare/Warfare.English-LatestUpToDate.yml' \
    'BepInEx/config/TherzieTranslations/Wizardry/Wizardry.English-LatestUpToDate.yml'; do
    test -f "$game/$file"
done
test -x "$game/start_game_bepinex.sh"
test ! -e "$game/winhttp.dll"
xcrun lipo "$game/doorstop_libs/libdoorstop_x64.dylib" -verify_arch arm64
xcrun lipo "$game/doorstop_libs/libdoorstop_x64.dylib" -verify_arch x86_64

"$manager" install --mod JsonDotNET --game "$game" --packages "$cache" | tee "$fixture/repeat.log"
grep -F 'The available files are already in place.' "$fixture/repeat.log"
"$manager" versions --mod JsonDotNET | grep '^13.0.3 '
"$manager" target --mod JsonDotNET --version 13.0.3 --packages "$cache"
"$manager" install --mod JsonDotNET --game "$game" --packages "$cache"
"$manager" check --game "$game" --packages "$cache" | grep -F 'JsonDotNET: installed 13.0.3 (verified package); target 13.0.3'
"$manager" target --mod JsonDotNET --version default --packages "$cache"
"$manager" install --mod JsonDotNET --game "$game" --packages "$cache"
test "$(cat "$HOME/Downloads/Fimbulsaga-ClientMods.zip")" = untouched
test "$(cat "$cache/ValheimModding-JsonDotNET-13.0.4.zip")" = untouched
test "$(find "$cache" -name '*.zip' | wc -l | tr -d ' ')" = 1
test -z "$(find "$cache" -name 'staging-*')"
rm "$game/BepInEx/plugins/"{Warfare/Warfare,Wizardry/Wizardry}.dll
"$manager" install --mod Warfare --game "$game" --packages "$cache"
test -f "$game/BepInEx/plugins/Warfare/Warfare.dll"
test ! -e "$game/BepInEx/plugins/Wizardry/Wizardry.dll"
"$manager" check --game "$game" --packages "$cache" | tee "$fixture/check.log"
grep -F 'JsonDotNET: installed 13.0.4 (verified package); target 13.0.4' "$fixture/check.log"
grep -F 'Warfare: installed 1.9.6 (verified package); target 1.9.6' "$fixture/check.log"
grep -F 'Epic Loot: installed 0.16.2 (verified package); target 0.16.2' "$fixture/check.log"
grep -F 'Quick Stack Store Sort Trash Restock: installed 1.4.16 (verified package); target 1.4.16' "$fixture/check.log"
