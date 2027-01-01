# Offline checks for Windows

## Isolated test runs

From the project root, run `python -B tools/perf/run_tests.py --scratch D:/Temp/rustifly -- --all-targets --all-features`.
The runner uses the pinned compiler and removes its per-run directory, including
test profiles and build output, when Cargo returns or fails. To reuse an existing
build cache across runs, set `CARGO_TARGET_DIR` explicitly. The caller owns that
cache and its cleanup.

## Check the RAM and CPU budget

Run `python -B tools/perf/compare_release.py TRIALS --check-budget` after paired
release measurements. Use the same `--repeat` and `--modes` as the recording.
The command writes the CSV even on failure. It checks the highest sampled
private working set of the process tree during each steady interval (25,000,000
bytes maximum), each trial's mean system CPU (below 0.050%), and the
duration-weighted pause CPU across trials (no increase). Missing counters,
different cover sets by byte count, and a stopped playback timeline fail the check.

Run longer trials when a single Windows scheduling tick changes the result.
The offline timeline does not exercise streaming or decoding. Passing this check
alone cannot establish continuous limits during real playback.

## Optional profile-guided builds

The standard Windows x64 build runs on baseline x64 CPUs. For a profile-guided
build, install the project's Rust toolchain with `llvm-tools`, fetch locked
dependencies, then run these commands from the repository root.

```powershell
python -B tools/perf/pgo.py --art <fixture-art-directory>
python -B tools/perf/pgo.py --build
```

Training runs the offline demo probe and replaces the local
`tools/perf/rustifly.profdata` only after a successful merge. Use
`--scratch <directory>` on the same drive as the checkout if the default
scratch root is unavailable. Retrain after toolchain or dependency changes.
Use `--v3` on both commands only for a local build on a compatible CPU.
Keep that machine-specific build out of the Windows downloads.

## Comparisons

Before editing, run `$env:RUSTIFLY_BASELINE = git rev-parse HEAD` in PowerShell. Keep that value in the same shell for the audio and graphics checks. They default to comparing your working tree with HEAD, so an unchanged tree only tests the harness. Use the same toolchain, flags, feature set, drivers and power profile on both sides. The Python scripts need psutil, ModernGL, NumPy and a local OpenGL 3.3 context. They run the embedded demo and generated test signals. They never start the account player, change firewall rules, move the pointer or require a foreground window.

## Preparing a comparison

Before editing, run `cargo test --locked --offline --all-features --lib --no-run` and copy the reported library test executable outside the build tree. The baseline must include the same `demo::tests::offline_frame_probe` fixture. To reproduce the 2.0.2 baseline in a separate clean checkout, copy only that test function from src/demo.rs into the same test module, immediately after accessible_app. The test hook is inactive in production.

Use a separate output directory for each comparison. From the project root run

```powershell
python -B tools/perf/build.py ../baseline.exe ../checked
```

This builds the x64 Windows release and matching all-feature test harness, then runs the checks. The workflow fails on a missing fixture, changed signal bits, differences in the phase sweep, steady-state allocations, changed reference shader pixels or a median regression over 10% in the tracked timings or sampled peak RSS. The threshold flags runs to investigate. It is not a quality tolerance. Ordinary Cargo builds remain independent of Python and graphics drivers.

To repeat checks without rebuilding, run

```powershell
python -B tools/perf/verify.py ../baseline.exe ../candidate.exe ../checked --rounds 5 --frames 60 --hours 3
```

## Reading the results

- `summary.csv` includes the median across alternating runs of CPU time, sampled process working set and UI preparation percentiles. Five views use eight warmup frames per size at 760 × 520, 1280 × 800 and 1920 × 1080. The debug test process includes the harness, not a complete release player. Counts over 60, 144, 240 and 360 Hz budgets cover only UI layout and tessellation, not presented or dropped frames.
- `blocks.csv` covers 480-frame stereo DSP calls at 48 kHz. Modes 1–4 mean Studio, Pure, Immersive and Studio with graphic and parametric EQ. The two versions alternate order across seven runs. Before timing, the program compares every output bit across five sample rates and two volume levels and checks delayed Pure against the original input.
- `peaks.csv` compares 128 phases of a quarter-rate test signal. `stress.log` is optional and covers accelerated processing after warmup. These tests cannot measure driver glitches, acoustic performance or a real device clock.
- `gpu.log` and `gpu.json` cover only the glass passes and one transition. The script compares full-resolution images and alternates 25 pairs of ten draws after four warmup pairs. OpenGL timer queries are in microseconds per draw sequence. Check for background GPU activity before interpreting small differences.

Use a separate real playback run to evaluate launch to first audible sample, actual streaming, full process-tree memory, device switching and graphics utilization. Retain the same track, quality, output path, volume, display size and cache state on both sides.

## Comparing Windows playback traces

Run `python -B tools/perf/windows_pair.py before.json after.json` for a matched pair from the same local playback session. The input format is illustrated in `test_windows_pair.py`. The script reads measurements only. The recorder must verify track identity across both launches and collect the same process family, including the decoder. Keep raw traces private.

Each sample stores elapsed time in seconds, focus and window state, audio peak, and process data. For each PID, supply cumulative CPU seconds, private working set, commit and total working set in bytes. Use raw Windows GPU Engine running times in 100 ns units. The report sums processes for each GPU engine, then takes the busiest engine. CPU is normalized across logical processors. Memory is the median across matched sample endpoints in MiB.

Foreground, background and minimized windows remain separate. A change of focus invalidates only the affected interval in both recordings. Check the unmatched count, audio signal, clock rates and duration before interpreting a small difference. Run `python -B tools/perf/test_windows_pair.py` to check the arithmetic.
