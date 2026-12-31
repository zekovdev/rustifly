"""Train or use a local Windows x64 profile without changing Cargo defaults."""
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SCRATCH = Path("D:/Temp/rustifly")
OUT = ROOT / "tools" / "perf" / "rustifly.profdata"
TRAINING = [("motion", 8), ("scroll", 8), ("playing", 12), ("karaoke", 6), ("stress", 12)]


def encoded_flags(profile: Path, *, train: bool, v3: bool) -> str:
    flags = ["-C", "target-feature=+crt-static"]
    if v3:
        flags.extend(["-C", "target-cpu=x86-64-v3"])
    option = "profile-generate" if train else "profile-use"
    flags.extend(["-C", f"{option}={profile.resolve().as_posix()}"])
    return "\x1f".join(flags)


def profdata_tool(env: dict) -> Path:
    libdir = subprocess.check_output(
        ["rustc", "--print", "target-libdir"], cwd=ROOT, env=env, text=True)
    tool = Path(libdir.strip()).parent / "bin" / "llvm-profdata.exe"
    if not tool.is_file():
        raise FileNotFoundError("Install llvm-tools for the project toolchain with rustup")
    return tool


def train_profile(args, work: Path, env: dict) -> None:
    tool = profdata_tool(env)
    raw = work / "raw"
    raw.mkdir()
    train = work / "train"
    art = train / "cache" / "art"
    art.mkdir(parents=True, exist_ok=True)
    for file in args.art.iterdir():
        if file.is_file():
            shutil.copyfile(file, art / file.name)
    if not any(art.iterdir()):
        raise ValueError("training needs a nonempty fixture art cache")

    if args.skip_build:
        target = Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    else:
        target = work / "target"
        env["CARGO_TARGET_DIR"] = str(target)
        env["CARGO_ENCODED_RUSTFLAGS"] = encoded_flags(raw, train=True, v3=args.v3)
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--offline",
             "--features", "demo", "--example", "frame_probe"],
            cwd=ROOT, env=env, check=True)
    exe = target / "release" / "examples" / "frame_probe.exe"
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["LLVM_PROFILE_FILE"] = str(raw / "raw-%p%m.profraw")
    for mode, seconds in TRAINING:
        frames = work / f"{mode}-frames.csv"
        subprocess.run([str(exe), mode, str(train), str(seconds), str(frames)],
                       cwd=ROOT, env=env, check=True)
    shards = sorted(raw.glob("*.profraw"))
    if not shards:
        raise RuntimeError("no profile data was written by the probe")
    merged = work / "merged.profdata"
    subprocess.run([str(tool), "merge", "-sparse", *map(str, shards),
                    "-o", str(merged)], env=env, check=True)
    if merged.stat().st_size == 0:
        raise RuntimeError("empty merged profile")
    merged.replace(OUT)
    print(f"wrote {OUT} ({OUT.stat().st_size} bytes from {len(shards)} shards)")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--art", type=Path, help="train on the fixture artwork cache")
    mode.add_argument("--build", action="store_true", help="use the trained profile")
    parser.add_argument("--skip-build", action="store_true", help="reuse an instrumented probe")
    parser.add_argument("--v3", action="store_true", help="local x86-64-v3 CPU only")
    parser.add_argument("--scratch", type=Path, default=SCRATCH)
    args = parser.parse_args(argv)
    if args.build and (args.skip_build or not OUT.is_file()):
        parser.error("--build needs a trained profile and cannot skip the build")
    if args.art and not args.art.is_dir():
        parser.error("training needs the fixture art cache (--art)")
    args.scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve(), prefix="rustifly-pgo-") as tmp:
        env = dict(os.environ, TEMP=tmp, TMP=tmp, TMPDIR=tmp)
        cargo_home = ROOT.parent / "cargo-home"
        if cargo_home.is_dir():
            env.setdefault("CARGO_HOME", str(cargo_home))
        if args.build:
            env["CARGO_ENCODED_RUSTFLAGS"] = encoded_flags(OUT, train=False, v3=args.v3)
            subprocess.run(["cargo", "build", "--release", "--locked", "--offline",
                            "--bin", "rustifly"], cwd=ROOT, env=env, check=True)
        else:
            train_profile(args, Path(tmp), env)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
