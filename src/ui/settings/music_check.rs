//! Explicit, read-only media check. Never hash a library during application startup.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Inventory = BTreeMap<PathBuf, [u8; 32]>;

#[derive(Default)]
struct Report {
    checked: usize,
    copies: Vec<(PathBuf, PathBuf)>,
    moved: Vec<(PathBuf, PathBuf)>,
    missing: Vec<PathBuf>,
}

fn compare(old: &Inventory, new: &Inventory) -> Report {
    let mut report = Report {
        checked: new.len(),
        ..Default::default()
    };
    let mut first = HashMap::new();
    let mut added = HashMap::<_, Vec<_>>::new();
    for (path, hash) in new {
        let original = first.entry(hash).or_insert(path);
        if *original != path {
            report.copies.push(((*original).clone(), path.clone()));
        }
        if old.get(path) != Some(hash) {
            added.entry(hash).or_default().push(path);
        }
    }
    for (path, hash) in old {
        if new.get(path) == Some(hash) {
            continue;
        }
        if let Some(target) = added.get_mut(hash).and_then(|v| v.pop()) {
            report.moved.push((path.clone(), target.clone()));
        } else {
            report.missing.push(path.clone());
        }
    }
    report
}

fn scan(roots: Vec<PathBuf>, cache: &Path) -> io::Result<Report> {
    let old = match std::fs::read(cache) {
        Ok(data) => serde_json::from_slice(&data).map_err(io::Error::other)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Inventory::new(),
        Err(e) => return Err(e),
    };
    let mut pending = roots;
    let mut files = Inventory::new();
    let mut buf = vec![0; 128 * 1024];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if entry.metadata()?.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if kind.is_dir() {
                pending.push(entry.path());
                continue;
            }
            let path = entry.path();
            let audio = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    [
                        "flac", "mp3", "ogg", "oga", "m4a", "wav", "aac", "opus", "alac", "aiff",
                    ]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
                });
            if !kind.is_file() || !audio {
                continue;
            }
            let mut input = std::fs::File::open(&path)?;
            let before = input.metadata()?;
            let mut hash = Sha256::new();
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
            let after = path.metadata()?;
            if before.len() != after.len() || before.modified()? != after.modified()? {
                return Err(io::Error::other("File changed during scan"));
            }
            files.insert(path, hash.finalize().into());
        }
    }
    let report = compare(&old, &files);
    let bytes = serde_json::to_vec(&files).map_err(io::Error::other)?;
    fastframe_file::write(cache, bytes)?;
    Ok(report)
}

#[derive(Clone)]
enum Status {
    Running,
    Done(Arc<Report>),
    Error(String),
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(user) = app.user_id() else { return };
    let roots = app.settings.music_folders();
    let cache = app.dirs.music_inventory_file(user);
    let id = egui::Id::unique(("music-check", &cache, &roots));
    let busy = egui::Id::unique(("music-check-busy", &cache));
    let state = ui.data(|d| d.get_temp::<Status>(id));
    let de = app.locale == crate::i18n::Locale::German;
    let t = |a: &'static str, b: &'static str| if de { a } else { b };
    let running = ui.data(|d| d.get_temp::<bool>(busy).unwrap_or_default());
    let caption = if running {
        t("Prüfung läuft …", "Checking files…")
    } else {
        t("Musikdateien prüfen", "Check music files")
    };
    if ui.add_enabled_ui(!running && !roots.is_empty(),|ui| theme::soft_button(ui,&app.palette,None,caption,false)).inner
        .on_hover_text(t("Vergleicht Dateiinhalte lokal und speichert den letzten Stand im Cache. Keine Musikdatei wird geändert.",
          "Compares file contents locally and caches the last scan. Music files stay untouched.")).clicked() {
        let ctx = ui.ctx().clone();
        ui.data_mut(|d| { d.insert_temp(busy,true); d.insert_temp(id,Status::Running); });
        let result=std::thread::Builder::new().name("music-check".into()).spawn(move || {
            let status = match scan(roots,&cache) {
                Ok(report) => Status::Done(Arc::new(report)),
                Err(e) => Status::Error(e.to_string()),
            };
            ctx.data_mut(|d| { d.remove::<bool>(busy); d.insert_temp(id,status); });
            ctx.request_repaint();
        });
        if let Err(e) = result { ui.data_mut(|d| { d.remove::<bool>(busy); d.insert_temp(id,Status::Error(e.to_string())); }); }
    }
    match state {
        Some(Status::Error(e)) => {
            ui.label(e);
        }
        Some(Status::Done(r)) => {
            ui.label(format!(
                "{} {}",
                r.checked,
                t("Dateien geprüft", "files checked")
            ));
            for (name, rows) in [
                (t("Identische Kopien", "Identical copies"), &r.copies),
                (t("Verschoben oder umbenannt", "Moved or renamed"), &r.moved),
            ] {
                if !rows.is_empty() {
                    crate::theme::disclosure(ui, format!("{name} · {}", rows.len()), |ui| {
                        for (a, b) in rows {
                            ui.label(format!("{}  →  {}", a.display(), b.display()));
                        }
                    });
                }
            }
            if !r.missing.is_empty() {
                crate::theme::disclosure(
                    ui,
                    format!(
                        "{} · {}",
                        t("Fehlend oder geändert", "Missing or changed"),
                        r.missing.len()
                    ),
                    |ui| {
                        for path in &r.missing {
                            ui.label(path.display().to_string());
                        }
                    },
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_contents_and_keeps_last_scan_after_error() {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let cache = root.path().join("state.json");
        let run = || scan(vec![music.clone()], &cache).unwrap();
        let a = music.join("a.FLAC");
        let b = music.join("b.mp3");
        std::fs::write(&a, b"aaaa").unwrap();
        std::fs::write(&b, b"bbbb").unwrap();
        std::fs::write(music.join("notes.txt"), b"aaaa").unwrap();
        let first = run();
        assert_eq!(first.checked, 2);
        assert!(first.copies.is_empty());
        assert!(scan(vec![music.join("absent")], &cache).is_err());
        std::fs::rename(a, music.join("renamed.flac")).unwrap();
        std::fs::remove_file(b).unwrap();
        std::fs::write(music.join("duplicate.flac"), b"aaaa").unwrap();
        let changed = run();
        assert_eq!(
            (
                changed.copies.len(),
                changed.moved.len(),
                changed.missing.len()
            ),
            (1, 1, 1)
        );
        assert!(run().moved.is_empty());
    }
}
