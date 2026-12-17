#!/usr/bin/env bash
# Stage a diagnostic against a real bench or death save without changing the shared walks.
set -euo pipefail
if [[ $# != 3 || ( $1 != death && $1 != return && $1 != before-cloak && $1 != rescue ) || ! -f $2 ]]; then
    echo "usage: bash $0 death|return|before-cloak|rescue CARD NEW_DIRECTORY" >&2
    exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
out=$3
mkdir -- "$out"
cp "$here"/../walks/*.walk "$out/"
ln -s "$(cd "$(dirname "$2")" && pwd)/$(basename "$2")" "$out/save.mcd"
cd "$out"
# A single token is required by the card directive.
if [[ $PWD =~ [[:space:]] ]]; then echo "Use an output path without spaces" >&2; exit 2; fi
route=fungus1-31-bench-to-hornet.walk
# Require unique, ordered boundaries so a changed walk cannot silently lose checks.
section() {
    awk -v start="$1" -v stop="$2" '
        start == "" && NR == 1 || start != "" && index($0, start) == 1 { a++; active=1 }
        active { print }
        stop != "" && index($0, stop) == 1 { b++; active=0; if (!a) exit 1 }
        END { if (a != 1 || (stop != "" && b != 1)) exit 1 }
    ' "${3:-$route}" || { echo "Check walk boundaries: $1 / $2" >&2; exit 1; }
}
if [[ $1 == death ]]; then
    title="Lose an arena life with Geo, accept the bench save, reboot and Continue"
elif [[ $1 == before-cloak || $1 == rescue ]]; then
    title="Quit after defeating Hornet, then return for the unclaimed Cloak"
    if [[ $1 == rescue ]]; then
        title="Climb to the Vengefly King from the Greenpath bench, rescue Zote and check the room after Continue"
        # Stop at the floor under the King before the through route heads west.
        section '' 'clear d20-h019-arc ' fungus1-20v02-chain.walk | sed '$d' > approach.walk
    fi
    # The second visit starts at the same bench with no Shade. Moss Knight's
    # gate is already cleared. Keep the first visit's walk intact.
    mkdir revisit
    cp fungus1-32-chain.walk moss-knight-defs.walk revisit/
    awk '/^--- / { use = ($2 == "fungus1-32-chain.walk") } use' "$here/return.patch" |
        (cd revisit && patch -F 0 -f -p0)
    grep -q '^check moss-won ' revisit/fungus1-32-chain.walk
else
    title="Return on the saved arena death card, recover the Shade before victory and dash"
    # Moss Knight's gate was cleared on the first visit. Two approaches also need new timing.
    patch -F 0 -f -p0 < "$here/return.patch"
    section 'wait until HK_HORNET_ENCOUNTERS == 1' 'wait until expr u8(HK_HERO_LOCK) == 0 timeout 900' > greeting-retry.walk
fi
{
    echo "name arena-shade-$1"
    echo "title $title"
    echo "max_ticks 160000"
    echo "sync poll"
    # Preserve source line numbers in generated block names.
    echo "# Earn this save in the preceding journey."
    echo "# The compiler hashes the resolved card before play."
    echo "card $PWD/save.mcd"
    echo "include continue-title.walk"
    if [[ $1 == death ]]; then
        # Keep the original corner position for the deliberate death and saved Shade.
        section '' 'hold left until x le 25.6 timeout 200 ' |
            sed 's/^hold left until x le 25\.6 /hold left until x le 28.8 /'
        cat "$here/death.walk"
    elif [[ $1 == rescue ]]; then
        section 'check bench-loaded ' 'include fungus1-32-chain.walk'
        echo 'include approach.walk'
        echo 'check ready HK_CHEATS == 0 ; HK_DEATHS == 0 ; HK_VK_PHASE == 0 ; HK_VK_RESCUED == 0'
        section 'include vk-climb.walk' '' walk-vengefly-king.walk
        section 'hold start until HK_PAUSED ' 'include continue-reload.walk' walk-cloak-continue.walk
        echo 'check restored HK_SAVE_LOADED == 1 ; HK_SAVE_ERRORS == 0 ; HK_CHEATS == 0 ; HK_DEATHS == 0'
        echo 'include fungus1-31b-chain.walk'
        echo 'include revisit/fungus1-32-chain.walk'
        echo 'include approach.walk'
        section 'include vk-climb.walk' '' walk-vengefly-king-rescued.walk
    elif [[ $1 == before-cloak ]]; then
        section '' 'check card-and-kill-stop '
        echo 'check only-hornet expr (u32(HK_WORLD_PLAYER) & 67108868) == 67108864 ; HK_DEATHS == 0 ; HK_CHEATS == 0'
        section 'hold start until HK_PAUSED ' 'include continue-reload.walk' walk-cloak-continue.walk
        echo 'check still-unclaimed expr (u32(HK_WORLD_PLAYER) & 67108868) == 67108864 ; HK_HORNET_ENCOUNTERS == 0 ; HK_SAVE_LOADED == 1'
        section 'include fungus1-31b-chain.walk' 'include fungus1-04.walk' |
            sed -E 's/^(show|check) /\1 return-/;s|^include fungus1-32-chain.walk$|include revisit/fungus1-32-chain.walk|'
        section 'walk 23.2' 'repeat 3 press up' | sed '$d'
        echo 'check no-refight HK_HORNET_ENCOUNTERS == 0 ; HK_HERO_LOCK == 0 ; expr u16(HK_HORNET_CLOAK_WAIT) == 0 ; HK_CHEATS == 0 ; HK_DEATHS == 0'
        section 'repeat 3 press up' ''
    else
        echo 'check persisted HK_SAVE_LOADED == 1 ; HK_SAVE_ERRORS == 0 ; HK_DEATHS == 0 ; HK_CHEATS == 0 ; HK_SHADE_PRESENT == 1 ; HK_SHADE_GEO_POOL gt 0 ; HK_GEO_WALLET == 0 ; HK_SHADE_HP gt 0'
        section '' 'include fungus1-04.walk'
        cat "$here/recover.walk"
        section 'loop hornet-fight ' '' | sed 's/HK_HORNET_ENCOUNTERS == 1/HK_HORNET_ENCOUNTERS == 0/g'
        echo 'check retired HK_SHADE_KILLS == 1 ; HK_SHADE_PRESENT == 0 ; HK_HORNET_HP == 0 ; HK_MODULE_TRAPS == 0 ; HK_MODULE_ADMIT_FAIL == 0 ; HK_MODULE_MISSING == 0 ; HK_INPUT_FAULT == 0'
    fi
} > arena.walk.tmp
mv arena.walk.tmp arena.walk
