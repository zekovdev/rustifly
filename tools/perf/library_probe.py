"""Time the current palette scan and sidebar permutation on synthetic rows.

Run from the repo root: python tools/perf/library_probe.py --scratch DIR
This is an isolated kernel test, not a Spotify request or full UI benchmark.
"""
import argparse
from pathlib import Path
import subprocess
import tempfile


def extract(path, start, end):
    source = Path(path).read_text(encoding="utf-8")
    if source.count(start) != 1:
        raise ValueError(f"Update the extraction marker for {path}: {start}")
    pos = source.index(start)
    return source[pos:source.index(end, pos)]


def source():
    palette = "src/ui/palette.rs"
    matcher = extract(palette, "let needle = query.trim().to_lowercase();", "let mut groups")
    scan = extract(palette, "let indices = liked", "Filtered { key, indices }")
    availability = extract("src/mix.rs", "pub(crate) fn available(", "\n}") + "\n}"
    reorder = extract("src/ui/sidebar.rs", "fn permute<T>(", "\n}") + "\n}"
    return (RUST.replace("/*match*/", matcher).replace("/*scan*/", scan)
            .replace("/*availability*/", availability).replace("/*reorder*/", reorder))


RUST = r"""
use std::{hint::black_box, time::Instant};

struct Artist { name: String }
struct Track {
    name: String, uri: String, artists: Vec<Artist>, is_local: bool,
    is_playable: Option<bool>, explicit: bool,
}
struct Song { track: Track }
struct Liked { items: Vec<Song> }
struct Settings { allow_explicit: bool }
struct App { settings: Settings }

mod mix {
    use super::Track;
    /*availability*/
}

/*reorder*/

fn lookup(app: &App, liked: &Liked, query: &str) -> Vec<usize> {
    /*match*/
    /*scan*/
    indices
}

fn measure<T>(n: usize, label: &str, mut work: impl FnMut() -> T, verify: impl Fn(&T)) {
    verify(&work());
    for block in 1..=15 {
        let start = Instant::now();
        let value = black_box(work());
        let elapsed = start.elapsed().as_nanos();
        verify(&value);
        println!("{n};{label};{block};{elapsed}");
    }
}

fn main() {
    println!("items;operation;trial;nanoseconds");
    let app = App { settings: Settings { allow_explicit: true } };
    for n in [1_000usize, 10_000, 100_000] {
        let liked = Liked { items: (0..n).map(|i| Song { track: Track {
            uri: format!("spotify:track:{i:022}"),
            name: format!("Track {i:06}"),
            artists: vec![Artist { name: format!("Artist {:04}", i % 997) }],
            is_local: false, is_playable: Some(true), explicit: false,
        }}).collect() };
        for (label, query, expected) in [
            ("first_eight", "track".to_owned(), (0..8).collect::<Vec<_>>()),
            ("last", format!("track {:06}", n-1), vec![n-1]),
            ("miss", "not present".to_owned(), vec![]),
        ] {
            measure(n, label,
                || lookup(black_box(&app), black_box(&liked), black_box(&query)),
                |result| assert_eq!(*result, expected));
        }
        // Fixed-width surrogate rows. Each call reverses the order in place.
        let mut rows: Vec<_> = (0..n).map(|i| [i; 32]).collect();
        let order: Vec<_> = (0..n).rev().collect();
        let mut reversed = false;
        measure(n, "reverse_256B_x64", || {
            permute(black_box(&mut rows), black_box(&order));
            reversed = !reversed;
            (rows[0][0], rows[n-1][0], reversed)
        }, |&(first,last,rev)| assert_eq!((first,last),if rev {(n-1,0)} else {(0,n-1)}));
        assert!(rows.iter().enumerate().all(|(i,r)| *r == [i; 32]));
    }
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    opts = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=opts.scratch) as root:
        src = Path(root) / "library_probe.rs"
        exe = src.with_suffix(".exe")
        src.write_text(source(), encoding="utf-8")
        subprocess.run(["rustc", "--edition=2024", "-Copt-level=3", "-Clto=fat",
                        "-Ccodegen-units=1", src, "-o", exe], check=True)
        subprocess.run([exe], check=True)


if __name__ == "__main__":
    main()
