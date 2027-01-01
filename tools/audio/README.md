# Audio measurements

Run the tools from the newer tree on the same machine. Before editing, save
the baseline in PowerShell with `$env:RUSTIFLY_BASELINE = git rev-parse HEAD`.
Keep that value while testing your branch. Without it, the block tests
compare the working tree with HEAD. A clean checkout is a self-check.
Use an empty output directory outside both trees. The offline tests require
no account, player session, or access to music.

## Rustifly audio modes

Run these commands from the project root with Rust and Python on PATH.
The WAV tool uses NumPy. Neither test launches the player or accesses a music service.

```powershell
python -B tools/audio/blocks.py > blocks.csv
python -B tools/audio/blocks.py --peaks > peaks.csv
python -B tools/audio/abx.py own-stereo.wav --pair pure immersive
python -B tools/audio/abx.py own-stereo.wav --pair studio immersive --preset 2 --trials 16 --listen
```

The block test needs a local baseline with the same audio modes.
It compiles both native DSP paths into one executable and checks the
Pure f32 null at 44.1, 48, 88.2, 96 and 192 kHz with the spectrum enabled.
Mode 1 compares Studio in both revisions using the same ten gains.
Mode 2 bypasses these settings in Pure. Mode 3 adds Immersive. Mode 4 adds the
31-band and parametric banks to Studio. Each condition gets 100 warmup blocks
and 1,800 measured blocks per run, 480 stereo frames per block at 48 kHz.
The order rotates across seven runs. The allocation counter covers only the
measured interval. Timings exclude decoding, the audio device and the UI.
The peak sweep isolates each detector with 128 phase offsets of a unit-amplitude
quarter-rate cosine. It excludes the startup transient. This is a known-crest
test at one frequency, not a standardized true-peak compliance test.

The blind test accepts local 16- or 24-bit stereo PCM WAV files, 32 to 192 kHz.
Use a short excerpt you own. It renders each mode through the same DSP and
limiter, compensates for delay, then matches stereo RMS within 0.01 dB and
leaves at least 3 dB of sample headroom. RMS matching does not guarantee
equal perceived loudness. Preset 0 is flat, 2 is Deep Bass. Pure ignores the
preset. Playback is opt-in on Windows and starts only when you choose a clip.
Select the trial count in advance. A/B order and X are randomized independently
on each trial. The one-sided exact binomial p-value measures identification.
Preference is recorded separately. No audio or answers are uploaded.

## Reproduce the earlier DSP suite

Tested with Rust 1.98.0 (Windows x64 MSVC), Python 3.12.10, NumPy 2.5.5,
SciPy 1.18.1, pyloudnorm 0.2.0, soundfile 0.14.0 and psutil 7.2.2.
Install these in a virtual environment. Set OPENBLAS_NUM_THREADS to 1.
Use the repo's locked Cargo cache, including the librespot checkout at
87687cb. The harness extracts the exact dynamic gain loop locally from
that revision. A dependency change requires a fresh review of the harness.

```powershell
cargo fetch --locked
python tools/audio/window.py
python tools/audio/measure.py ../baseline . ../measurements
```

In this two-tree study the default chain uses Studio, including its linked
limiter. Full-scale random input is expected to trigger protection. For the
separate Pure bypass null test, run `blocks.py` above. The timings from the
two tools cover different frame sizes, filters and sample-rate conversions.

For the optional Windows callback test, build the test dependencies with
`cargo test --locked --offline --features demo --lib --no-run` and add
`--live-deps target/debug/deps` to the measurement command. Use the actual
target directory with a single matching CPAL rlib. This requires a dedicated
CABLE Input (VB-Audio Virtual Cable) endpoint set to stereo float at 48 kHz.
The probe processes data in the callback and sends silence to that endpoint.
It never falls back to the default device. Two 12-second runs per engine
record callback times, DSP times and CPAL stream errors. Jitter is the
absolute deviation from the preceding buffer duration after the first
second. This does not measure hardware jitter, DAC latency or every dropout.

## Read the results

- The probes compile each tree's production EQ, limiter and resampler with
  the same rustc flags. The default chain uses unity volume, EQ off, linked
  peak protection and f32 output. SRC measurements isolate rate conversion.
  The preset tests use Deep Bass with automatic headroom off for an explicit
  target. Timings use headroom on. The only simulated normalization input is
  a known metadata gain of 1.25, tested against a calibrated four-second burst.
- FFT metrics use the middle second of a 997 Hz sine at −12 dBFS, 44.1 to
  48 kHz. The analysis band is 20 Hz to 20 kHz. THD uses harmonics 2 through
  20. SNR excludes those bins. IMD reports the vector norm of the 1, 17 and
  20 kHz products relative to 18 and 19 kHz. These figures characterize
  digital arithmetic. Avoid extrapolating them to a DAC or perceptual limits.
- A spaced impulse train recovers all rational converter phases on a 5 Hz
  grid. The stopband starts at 22.05 kHz. An independent 16x Kaiser-windowed
  sinc reconstruction estimates peaks with both signal edges padded.
  PCM nulls include the float sink after compensating limiter delay.
- Each performance profile has ten alternating pairs, 500 warmup blocks,
  then 12,000 measured stereo blocks of 256 frames per run. CPU time includes
  setup and reporting, normalized to the audio duration of all 12,500 blocks.
  RSS is sampled while the probe waits after flushing its timing data.
  Compare individual runs as well as medians. These processes exclude the UI.
- The four WAVs are loudness-matched renders of the same synthetic PCM24
  FLAC. Compare only within a profile. No human listening result is inferred.
  For a blind session randomize A/B and X independently each trial, keep the
  same device and volume throughout, and preselect the trial count and test
  before listening. Record preference separately from identification.
- A streaming-client comparison needs the same verified master on both
  paths, the same endpoint, format and DSP settings, and aligned lossless
  captures with gain matched within 0.1 dB. Verify the served quality per
  track. Test normalization separately. Local-file playback is a separate
  experiment and cannot establish the streaming result.

---

Built by [zekovdev](https://github.com/zekovdev).
