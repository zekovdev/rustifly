"""Offline Windows benchmark. Run with the official Blood, Clang and Rust on PATH.
Run in the development checkout containing the baseline revision baa1e08.
TEMP must point at a dedicated scratch parent. No source or media is uploaded.
"""
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = """Package {
 name: "cover"
 version: "0.1.0"
 ffi: Ffi { symbols: ["shrink"] }
}
"""
KERNEL = """namespace cover

@export("shrink") pub fn shrink(src: [u8], mut dst: [u8], w: u64, h: u64, channels: u64) -> i32 {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || (channels != 3 && channels != 4) { return 1 }
    if w % 2 != 0 || h % 2 != 0 || src.len() != w*h*channels || dst.len() != w*h*channels/4 { return 2 }
    // SPECIALIZE_CHANNELS
    0
}
"""
LOOP = """
    for y in 0..(h/2) {
        for x in 0..(w/2) {
            let a = (2*y*w + 2*x)*channels
            let b = a + w*channels
            let p = (y*(w/2) + x)*channels
            for c in 0..channels {
                let s = src[a+c].to_u32() + src[a+channels+c].to_u32() + src[b+c].to_u32() + src[b+channels+c].to_u32()
                dst[p+c] = ((s + 2) / 4).to_u8()
            }
        }
    }
"""
KERNEL = KERNEL.replace(
    "// SPECIALIZE_CHANNELS",
    "if channels == 3 {" + LOOP.replace("channels", "3") +
    "} else {" + LOOP.replace("channels", "4") + "}",
)
HOST = r"""
use std::{hint::black_box,time::Instant};

#[link(name = "cover", kind = "raw-dylib")]
unsafe extern "C" {
    fn shrink(src: *const u8, n: usize, dst: *mut u8, m: usize, w: u64, h: u64, c: u64) -> i32;
}
fn run<const C:usize>(w:u32,h:u32) {
    let mut state=127u32;
    let input:Vec<u8> = (0..w as usize*h as usize*C).map(|_| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state>>24) as u8
    }).collect();
    let before=|| baseline::<C>(black_box(&input),w,h,w/2,h/2);
    let rust=|| thumbnail::<C>(black_box(&input),w,h,w/2,h/2);
    let blood=|| {
        let mut out=vec![0u8;input.len()/4];
        let a=black_box(&input);
        // Both views have the exact lengths checked by the DLL, with independent storage.
        let status=unsafe {shrink(a.as_ptr(),a.len(),out.as_mut_ptr(),out.len(),w as u64,h as u64,C as u64)};
        assert_eq!(status,0);
        out
    };
    let expected=rust();
    assert!(before()==expected && blood()==expected);
    let rounds=(8_000_000/input.len()).clamp(2,5000);
    for pair in 0..13 {
        let mut times=[0f64;3];
        let orders=[[0,1,2],[2,1,0],[1,2,0],[0,2,1],[2,0,1],[1,0,2]];
        for i in orders[pair%6] {
            let start=Instant::now();
            if i==0 {for _ in 0..rounds {black_box(rust());}}
            else if i==2 {for _ in 0..rounds {black_box(before());}}
            else {for _ in 0..rounds {black_box(blood());}}
            times[i]=start.elapsed().as_secs_f64()*1e6/(rounds as f64);
        }
        if pair!=0 {println!("{w},{h},{C},{pair},{rounds},{:.4},{:.4},{:.4}",times[0],times[1],times[2]);}
    }
}
fn main(){
    println!("width,height,channels,pair,iterations,rust_us,blood_us,baseline_us");
    for (w,h) in [(2,2),(64,64),(154,98),(384,384),(640,640),(2048,2048)] {
        run::<3>(w,h);
        run::<4>(w,h);
    }
}
"""


def main():
    scale = (ROOT / "src/images/scale.rs").read_text(encoding="utf-8")
    old = subprocess.check_output(
        ["git", "show", "baa1e08:src/images/scale.rs"], cwd=ROOT, text=True, encoding="utf-8"
    )

    def function(name, source=scale):
        start = source.index("fn " + name)
        return source[start:source.index("\n}", start)+2] + "\n"

    assert function("clamp_i(", old) == function("clamp_i(")
    baseline = function("thumbnail<", old).replace("fn thumbnail<", "fn baseline<", 1)
    with tempfile.TemporaryDirectory(dir=os.environ["TEMP"]) as folder:
        tmp = Path(folder)
        (tmp / "package.blood").write_text(MANIFEST, encoding="utf-8")
        (tmp / "lib.blood").write_text(KERNEL, encoding="utf-8")
        code = "#[inline]\n" + function("clamp_i(") + baseline + function("thumbnail<") + HOST
        (tmp / "host.rs").write_text(code, encoding="utf-8")
        subprocess.run(["blood", "build", "--release", "--opt", "3", "--lto", "full",
                        "--offline", "--emit", "cdylib", "-o", "cover.dll"],
                       cwd=tmp, env=dict(os.environ, BLOOD_CPU="generic"), check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run(["rustc", "--edition=2024", "-Copt-level=3", "-Clto=fat",
                        "-Ccodegen-units=1", "-Ctarget-cpu=x86-64", "host.rs"],
                       cwd=tmp, check=True)
        subprocess.run([tmp / "host.exe"], cwd=tmp, check=True)


if __name__ == "__main__":
    main()
