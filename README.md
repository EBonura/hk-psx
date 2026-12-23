# hk-psx

> **Largely written with agentic coding.** I direct the agents and test their work in two places: PSoXide's emulator, which profiles every cycle, and a real PlayStation, which shows me where the emulator is wrong. Working between them is where the accuracy and the speed come from. [How PSoXide is built](https://ebonura.github.io/PSoXide/how-its-built/)

Build a PlayStation disc from your own Windows Steam copy of Hollow Knight.
The conversion tools read the game's Unity files locally. The first playable
section covers King's Pass, Dirtmouth, the Forgotten Crossroads and Greenpath,
through the first Hornet fight and the Mothwing Cloak. The rest of the game
is outside this build's scope.

## First disc from the Windows Steam game

Use the Windows Steam installation of Hollow Knight. The build reads its
Unity data directly. On macOS the discovery tool searches CrossOver
bottles. Use the Mac path to the folder containing `hollow_knight_Data`,
even if the game runs inside a Windows bottle.

Install Git, rustup, Python 3.11 or later with venv, and
`mipsel-none-elf-objdump`. Start in a directory without spaces. Keep the
two dependencies beside this repository and use full clones so the pinned
commits are available.

```sh
git clone https://github.com/EBonura/PSoXide.git
git clone https://github.com/EBonura/PSoXide-emulator.git
git clone https://github.com/EBonura/hk-psx.git
cd hk-psx
rustup show
export HK_DIR="/path/to/Hollow Knight"
python3 tools/doctor.py --hollow-knight "$HK_DIR"
```

Replace the quoted path first. Stop if discovery fails. A detected Unity
header confirms the directory layout only. To verify the installation
itself, use Steam's file verification before building.

The runtime uses an SDK export. The overlay publisher also needs a clean
Git checkout at the same revision. Create the worktree once from the
repository root. Keep it beside the game so your main SDK stays untouched.

```sh
mkdir -p .psoxide
rev=$(sed -n 's/.*"revision": "\([0-9a-f]*\)".*/\1/p' sdk.lock.json)
git -C ../PSoXide worktree add --detach "$PWD/../hk-overlay-sdk" "$rev"
git -C ../PSoXide archive "$rev" | tar -x -C .psoxide
```

Set both environment variables in each new shell. Keep `HK_DIR` from
the discovery step above and set the publisher path before building.

```sh
export HK_OVERLAY_SDK="$PWD/../hk-overlay-sdk"
cargo hk-build build --hollow-knight "$HK_DIR" --library "$PWD/dist" --no-validate
```

Open **dist/Hollow Knight (hk-psx).cue** with its matching BIN beside it.
Keep the generated files private. The first build sets up Python packages,
converts the game and builds the retail disc with opening movies.
`--no-validate` leaves the emulator tapes for a separate test build.
The host tests, room placement proofs, hazard and stack checks, disc
checks and memory budget tests still run. A failed check stops the build.
Without `--library`, the builder replaces the matching files under
`~/Downloads/ps1 games`. Use the same output directory for later checks.

## Check the build and choose a replay

The first link measures room requirements using a placeholder table.
The publisher must reject that link. The builder then generates the
placement table and publishes a second link only after checking its
actual room history, executable, chunks and placement table. Look for
`.hkpsx/build-normal.json` for hashes and memory use.

The retail disc reads live input. For a real-time diagnostic, use its own
link map and a matching emulator checkout with `psoxide-gate` built.

```sh
cp build/hk-psx-normal.map dist/game.map
cargo hk-build walk-realtime tools/walks/walk-hornet-fight.walk "$PWD/dist" "$PWD/dist/hornet.toml"
psoxide-gate run "$PWD/dist/hornet.toml" --out "$PWD/dist/hornet-results"
```

The Hornet check starts from a prepared card. Its timing depends on loads.
It does not certify a continuous playthrough.

The [recorded inputs](tools/tapes) depend on fixed controller polls.
They require a separate `route-input` build without movies. Passing the
retail disc to `cargo hk-build validate` must fail. For those tests use
[the route guide](docs/ROUTES.md), a separate library, and the matching
gate binary and SHA-256. Keep the retail library separate from test builds.
Copy evidence out of `.hkpsx/validate` before rerunning validation.

`cargo hk-build` is an alias (`.cargo/config.toml`) for the driver, which lives in
the host tool workspace (`host/Cargo.toml`, with the Rust cookers); the repository root is the PS1 game's
workspace, so the guest's symbols and layout do not depend on where the
checkout sits. The driver (`host/hk-build/main.rs`) orders the
cookers, the guest cargo build, the disc packer and the replays, and fails the build when a route stops early or reports a fault.
Three caches keep it fast: the region cook (per region, misses cooked by one
worker process per scene), the asset stage (skipped when no cooker code, the
region report or a generated output changed) and the menu. `--recook` bypasses the caches.

The cookers are moving from Python (`host/*.py`) to Rust, one tool at a time,
each port byte-identical to the Python it replaces before the Python goes.
The Rust side is `host/hk-unity` (the reader for the install's Unity files,
with `hk-dotnet` for the managed assemblies), `host/hk-pil` (the image
operations the cookers use, written from the textbook definitions and matching
the earlier Pillow output pixel for pixel), `host/hk-lz4` (the LZ4 block codec,
written from the published format; its blocks decode to the same bytes as the
Python lz4 module's but are about 0.8 percent smaller on the real cook files) and `host/hk-cook` (the
cookers; `props` so far), which the driver runs in-process.

The chosen library contains the BIN, CUE and a matching provenance JSON.
The installer can remove an earlier pair named `hk-psx.bin` and `hk-psx.cue`
from that directory. Choose another library to retain an earlier build. `--telemetry` selects
an instrumented build at the same path; the legacy `--candidate` flag is an alias
for a normal build. `.hkpsx/build.json` identifies the currently playable EXE,
map and disc hashes. Run gameplay and traversal validators separately; building
does not claim those checks pass. See `docs/STATUS.md` for known failures.

On the title, Up/Down selects Start Game, Options, Controls or Cheats;
Cross/Start opens the selection and Circle returns. Options also sets
brightness (five steps either way, one blended quad over the frame, free at the
default) and the screen position (16 pixels either way in the display range);
like the volumes they last for the session. Start Game lists the four
save profiles: an empty one starts a new game at the opening marker and a used one continues from its bench. In gameplay, the D-pad or left stick moves, Cross jumps, Square swings
the nail, and Circle casts on a tap and focuses to heal with SOUL on a hold. Up + Square attacks
upward; airborne Down + Square attacks downward. At a bench, Up sits and the
prompt saves to the card in port 1. At a tablet's Inspect prompt, press Up or
Down to read, Cross to advance or close, Circle to close. Start opens the pause
menu, whose Controls page lists every binding; Select opens the charm board. R2 dashes, hold L2 for
Crystal Heart, hold Triangle for the Dream Nail, R1 quick casts and L1 holds the quick map (the original's
own PlayStation layout; the map needs one bought from Cornifer). The Cheats page's Reset session row
resets the development session. Open the CUE to play: the standalone EXE needs its matching disc.

The builder locates Windows files, checks source and generated-output hashes,
cooks when those inputs change, validates the pack, compiles the guest, checks
final executable code for R3000 hazards and writes the disc. --recook forces
conversion; --telemetry includes emulator-only profiling. Normal builds omit it.
Only the tested Windows format is accepted. The macOS copy is never a fallback.
An explicit telemetry build replaces the same disc and EXE; a subsequent normal
build restores the normal instrumentation setting.

## Emulator and validation

Telemetry and poll-based replay builds use separate guest settings.
Keep them out of the retail library. See [the route guide](docs/ROUTES.md)
for input and movie requirements. The quick start above covers the
retail disc only.

The separate `tools/validate.py` tool runs the actual CUE with the verified embedded/HLE boot path,
scripted pad input, title/entry checks, grass/reset, door progression, enemy combat,
software/hardware display captures, audio, stack profiling and repeatability checks. It writes ignored local
evidence and a JSON summary. This emulator boot
path does not prove real BIOS or console boot. The disc has no Sony system area;
a suitable homebrew loader is required for later hardware testing. No disc is
burned automatically.

```sh
.venv/bin/python -m unittest discover -s tests
cargo test --manifest-path shared/hk-format/Cargo.toml --locked
cargo test --manifest-path shared/hk-sim/Cargo.toml --locked
cargo test --manifest-path shared/hk-cache/Cargo.toml --locked
python3 tools/test_world.py
.venv/bin/python host/inspect_source.py
.venv/bin/python host/inspect_il.py HeroController HeroAnimationController GameManager
```

## Layout and source-only policy

- host/: Unity readers, cooker, local inspection and guest build orchestration.
- shared/: checked cooked format and deterministic simulation crates.
- game/: no_std PS1 guest using PSoXide hardware components.
- tools/: Windows discovery, one-command build and emulator validation.
- docs/: source observations, budgets, format and current handoff.
- .hkpsx/, .psoxide/, .venv/, local/, reference/, data/, build/, dist/, captures/:
  ignored local dependencies, retail inputs, converted content and evidence.

Steam files and saves are read-only. Do not distribute generated assets or discs.
See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for licenses and source tools.

### Shared FSM module publication

Ordinary `hk-psx-build build` / `host/build_guest.py` builds now run the Rust
`hk-module-publish` pipeline: same-ELF batch composition, complete dependency
hazard/stack guards, hardened publication, then exact transport chunk binding.
Set `HK_OVERLAY_SDK` to a clean complete SDK checkout at
`c5770f2edd71d5c4d037129979766e43b7812546` (`SDK_TOOL_REVISION`) before building. The driver builds
`overlay-compose`, `hazard-patch`, `hazard-scan` and `stack-guard` from that
checkout into its private `CARGO_TARGET_DIR/overlay-sdk-tools`. Missing or
different host-tool source fails before guest compilation.

The overlay tools and the runtime in `sdk.lock.json` use the same revision.
The driver verifies the two inputs independently. Production ELF measurement
(`--elf-only --work PATH`) stops before publication. Profiling remains a
separate build mode and does not qualify the ordinary shared-module release.

The publisher retains full scene content, carried-module occupancy, fixed
pool and stack limits. It rejects escaped cold pointers; no pinned callback
exception is used. Manual memory-card Save remains the only card writer.
