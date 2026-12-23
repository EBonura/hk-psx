# Short combat trials from an earned bench card

Use this host diagnostic to compare controller timing within one guest and disc.
Always verify progression and full-fight cadence in the normal cold walk. This tool
does not establish a release result, reproduce physical hardware or carry an
emulator state across builds.

## Inputs

Use a gate binary with card-fixture support in `probe-suffix --stdin`. First run
the expanded, poll-synchronized Fungus1_31 bench-to-Hornet walk through the
ordinary gate with pad audit, conformance and GPU FIFO checks. Keep its tick log
and include the RAM symbols in `WATCH` in [hornet_probe.rs](hornet_probe.rs).
Keep the disc, symbol map and earned card at the paths in the generated TOML.

Choose two **HK_INPUT_POLLS** values during active combat. These are guest
counts, which differ from emulator port polls and VBlank ticks. For example,
with the 67b5c032 diagnostic, build and run from this checkout using paths to
the gate, expanded journey and cold ticks.

```sh
scratch="$(mktemp -d)"
rustc --edition=2021 -O tools/frame-pacing/hornet_probe.rs -o "$scratch/probe"
"$scratch/probe" "$gate" "$journey" "$ticks" "$scratch/window.toml" 15335 15935 5 15 30
rustc --edition=2021 -O --test tools/frame-pacing/hornet_probe.rs -o "$scratch/tests"
"$scratch/tests"
```

The output TOML must be new. One file is reused for each candidate after the
gate confirms readiness. The source walk, card and disc are left untouched.
The gate keeps the checkpoint in memory. A new process pays for the prefix again.

## Reading the result

The driver preserves the generated controller block and original stop conditions.
It splits the loop at the first round boundary reaching each requested poll count.
The resulting window can overshoot either requested count. The tool prints actual
ticks and estimates frequency from guest presentations divided by refreshes at
59.94 Hz. Compare both window lengths and damage before drawing conclusions.

The first measurement includes the full prefix. The second restores the identical
control. Further trials insert the listed neutral-pad delays at the anchor.
A final zero-delay restore checks for contamination across candidates. The tool
requires the live control to match the cold tick log at both boundaries and
requires matching control checkpoint and state digests. It rejects inactive
combat, deaths, cheats, missed VBlanks and input faults at observed steps.
Only selected boundaries are checked. Keep the ordinary full input replay,
frame log and outcome checks as the authority.
