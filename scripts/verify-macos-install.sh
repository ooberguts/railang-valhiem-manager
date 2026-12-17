#!/bin/bash
set -euo pipefail

manager=${1:?Usage: verify-macos-install.sh path-to-manager}
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
export HOME="$fixture/Home"
game="$fixture/Steam Library/steamapps/common/Valheim"
cache="$fixture/Package Cache"
mkdir -p "$game/valheim.app/Contents/MacOS"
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

"$manager" install --offline --game "$game" --packages "$cache" | tee "$fixture/repeat.log"
grep -F 'The available files are already in place.' "$fixture/repeat.log"
rm "$game/BepInEx/plugins/"{Warfare/Warfare,Wizardry/Wizardry}.dll
"$manager" install --mod Warfare --offline --game "$game" --packages "$cache"
test -f "$game/BepInEx/plugins/Warfare/Warfare.dll"
test ! -e "$game/BepInEx/plugins/Wizardry/Wizardry.dll"
"$manager" check --game "$game" --packages "$cache" | tee "$fixture/check.log"
grep -F 'Warfare: installed 1.9.6 (verified package); target 1.9.6' "$fixture/check.log"
grep -F 'Epic Loot: installed 0.16.2 (verified package); target 0.16.2' "$fixture/check.log"
grep -F 'Quick Stack Store Sort Trash Restock: installed 1.4.16 (verified package); target 1.4.16' "$fixture/check.log"

# A Windows client ZIP can contribute mods on Mac while the native loader comes from the cache.
mkdir -p "$fixture/base/BepInEx/plugins/"{EpicLoot,Warfare} "$fixture/base/BepInEx/core"
cp "$game/BepInEx/plugins/Warfare/Warfare.dll" "$fixture/base/BepInEx/plugins/Warfare"
printf 'Old Epic Loot' > "$fixture/base/BepInEx/plugins/EpicLoot/EpicLoot.dll"
printf 'Old Quick Stack' > "$fixture/base/BepInEx/plugins/QuickStackStore.dll"
printf 'Windows loader' > "$fixture/base/winhttp.dll"
printf 'Old managed core' > "$fixture/base/BepInEx/core/BepInEx.dll"
(cd "$fixture/base" && /usr/bin/zip -q -r "$fixture/base.zip" BepInEx winhttp.dll)
shasum -a 256 "$game/BepInEx/plugins/EpicLoot/EpicLoot.dll" "$game/BepInEx/plugins/QuickStackStore/QuickStackStore.dll" > "$fixture/mods-before.txt"
"$manager" install --offline --game "$game" --packages "$cache" --base "$fixture/base.zip" |
    tee "$fixture/base.log"
grep -F 'Using Warfare 1.9.6 from the client ZIP' "$fixture/base.log"
grep -F 'Preparing Epic Loot 0.16.2' "$fixture/base.log"
grep -F 'Preparing Quick Stack Store Sort Trash Restock 1.4.16' "$fixture/base.log"
shasum -a 256 "$game/BepInEx/plugins/EpicLoot/EpicLoot.dll" "$game/BepInEx/plugins/QuickStackStore/QuickStackStore.dll" > "$fixture/mods-after.txt"
cmp "$fixture/mods-before.txt" "$fixture/mods-after.txt"
test ! -e "$game/BepInEx/plugins/QuickStackStore.dll"
test ! -e "$game/winhttp.dll"
