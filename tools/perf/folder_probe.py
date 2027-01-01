"""Compare old and current folder projections with reproducible synthetic inputs.

From the repository root run python tools/perf/folder_probe.py --scratch DIR.
This isolates the row builder, excluding cache-key hashing, rendering, and I/O.
Reported bytes are retained vector and string capacities, excluding allocator
overhead, source data, and intermediate hash tables. They are not process RAM.
"""
import argparse
from pathlib import Path
import subprocess
import tempfile


def item(source, prefix):
    start = source.index("\n" + prefix) + 1
    return source[start:source.index("\n}", start) + 2]


def source(revision):
    path = "src/ui/sidebar.rs"
    old = subprocess.check_output(["git", "show", f"{revision}:{path}"]).decode()
    new = Path(path).read_text(encoding="utf-8")
    page = item(Path("src/model.rs").read_text(encoding="utf-8"), "pub enum Page")
    for marker in ["struct Entry {", "fn playlist_entry("]:
        if item(old, marker) != item(new, marker):
            raise ValueError(f"{marker} changed; review the fixture")
    return (RUST.replace("/* shared */", "\n".join([
        page, item(new, "struct Entry {"), item(new, "fn playlist_entry("),
        item(new, "enum TreeRow {")]))
        .replace("/* old */", "\n".join(item(old, "fn " + name + "(") for name in [
            "folder_rows", "folder_visible_playlists", "folder_playlists"]))
        .replace("/* new */", "\n".join(item(new, "fn " + name + "(") for name in [
            "folder_rows", "folder_counts", "visit_folder_rows"])))


RUST = r"""
#![allow(dead_code)]
use std::{hint::black_box, time::Instant};

mod player {
    pub enum RootlistEntry { FolderStart { id: String, name: String }, FolderEnd, Playlist(String) }
}
mod api {
    pub mod models {
        pub struct Playlist {pub id: String, pub name: String, pub uri: String, pub owned: bool}
        impl Playlist {pub fn owned_by(&self, user: &str) -> bool {self.owned && user == "me"}}
    }
}
use api::models::Playlist;
use player::RootlistEntry;
struct Settings {library_by_you: bool, pinned_contexts: Vec<String>}
struct Library {playlists: Loaded}
struct Loaded(Vec<Playlist>);
impl Loaded {fn get(&self) -> Option<&Vec<Playlist>> {Some(&self.0)}}
#[derive(Clone, Copy)]
struct Locale;
impl Locale {
    fn playlist_count(self, n: u32) -> String {format!("{n} playlists")}
    fn folder_playlist_count(self, n: u32) -> String {self.playlist_count(n)}
}
fn gettext(_: Locale, s: &str) -> std::borrow::Cow<'_,str> {s.into()}
struct App {
    rootlist: Vec<RootlistEntry>, library: Library, settings: Settings,
    collapsed_folders: Vec<String>, locale: Locale,
}
impl App {
    fn user_id(&self) -> Option<&str> {Some("me")}
    fn can_edit_playlist(&self, p: &Playlist) -> bool {p.owned}
}
/* shared */
mod before {
    use super::*;
    pub(super) fn project(app: &App) -> Vec<Entry> {
        let mut rows = Vec::new();
        folder_rows(app, "me", &mut rows);
        rows
    }
    /* old */
}
/* new */
fn make(n: usize, filtered: bool) -> App {
    let mut rootlist = Vec::new();
    let mut playlists = Vec::new();
    for i in 0..n {
        if i % 10 == 0 {
            rootlist.push(RootlistEntry::FolderStart {
                id: format!("folder-{i}"), name: format!("Folder {i}"),
            });
        }
        let id = format!("{i:022}");
        let uri = format!("spotify:playlist:{id}");
        rootlist.push(RootlistEntry::Playlist(uri.clone()));
        playlists.push(Playlist { id, uri, name: format!("Playlist {i}"), owned: i % 3 != 0 });
        if i % 10 == 9 {rootlist.push(RootlistEntry::FolderEnd);}
    }
    App {library: Library {playlists: Loaded(playlists)}, rootlist,
        settings: Settings {library_by_you: filtered, pinned_contexts: vec![]},
        collapsed_folders: vec![], locale: Locale}
}
fn bytes(rows: &Vec<Entry>) -> usize {
    rows.capacity() * size_of::<Entry>() + rows.iter().map(|e| {
        e.name.capacity() + e.subtitle.capacity() + e.grid_subtitle.capacity()
        + e.uri.capacity() + e.folder.as_ref().map_or(0, |f| f.0.capacity())
        + match &e.page {Page::Playlist(id) => id.capacity(), _ => 0}
    }).sum::<usize>()
}
fn compact(app: &App) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    visit_folder_rows(app, false, |row, _, _| rows.push(row));
    rows
}
fn expanded(app: &App) -> Vec<Entry> {
    let mut rows = Vec::new();
    folder_rows(app, "me", &mut rows);
    rows
}
fn timed<T>(run: impl FnOnce() -> T) -> u128 {
    let start = Instant::now();
    let result = black_box(run());
    let ns = start.elapsed().as_nanos();
    drop(result);
    ns
}
fn main() {
    println!("playlists,owned_only,trial,old_ns,expanded_ns,compact_ns,old_bytes,compact_bytes");
    for n in [1000, 10000] {
        for filter in [false, true] {
            let app = make(n, filter);
            let old = before::project(&app);
            let full = expanded(&app);
            let dock = compact(&app);
            assert_eq!(old.len(), dock.len());
            assert_eq!(old.len(), full.len());
            for ((a,b),c) in old.iter().zip(&full).zip(&dock) {
                assert_eq!((&a.name,a.playlist_index,&a.folder,a.depth),
                           (&b.name,b.playlist_index,&b.folder,b.depth));
                match c {
                    TreeRow::Playlist(i) => assert_eq!(a.playlist_index, Some(*i)),
                    TreeRow::Folder(i) => match &app.rootlist[*i] {
                        RootlistEntry::FolderStart{id,name} => {
                            assert_eq!(&a.name, name);
                            assert_eq!(&a.folder.as_ref().unwrap().0,id);
                        }
                        _ => panic!("missing folder"),
                    },
                }
            }
            let old_bytes = bytes(&old);
            let new_bytes = dock.capacity() * size_of::<TreeRow>();
            for trial in 0..15 {
                let mut times = [0;3];
                for j in 0..3 {
                    let k = (trial+j)%3;
                    times[k] = match k {
                        0 => timed(|| before::project(black_box(&app))),
                        1 => timed(|| expanded(black_box(&app))),
                        _ => timed(|| compact(black_box(&app))),
                    };
                }
                println!("{n},{filter},{trial},{},{},{},{old_bytes},{new_bytes}",
                         times[0],times[1],times[2]);
            }
        }
    }
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--before", default="5891bce")
    opts = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=opts.scratch) as root:
        src = Path(root) / "folder_probe.rs"
        exe = src.with_suffix(".exe")
        src.write_text(source(opts.before), encoding="utf-8")
        subprocess.run(["rustc", "--edition=2024", "-Copt-level=3", "-Clto=fat",
                        "-Ccodegen-units=1", src, "-o", exe], check=True)
        subprocess.run([exe], check=True)


if __name__ == "__main__":
    main()
