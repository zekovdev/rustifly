//! Opens links and folders with the desktop.
//!
//! Other platforms use the `open` crate. Windows uses `ShellExecuteW` because
//! the crate's PowerShell launcher can be unavailable (#107), while
//! `cmd /c start` expands percent-encoded URL segments as environment
//! variables.

use std::ffi::OsStr;
use std::io;

/// Opens a URL or a path in whatever the desktop uses for it.
#[cfg(not(windows))]
pub fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    open::that(target.as_ref())
}

/// Opens a URL or a path in whatever the desktop uses for it.
#[cfg(windows)]
pub fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    // Shell extensions may require COM. Keep an existing apartment mode if
    // the worker thread was already initialized.
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };

    let file = wide(target.as_ref());
    let verb = wide(OsStr::new("open"));
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Anything above 32 opened. At or below it the value is one of the
    // old SE_ERR_ codes, which the thread's last error carries too.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The paths and contents are fixed at build time. No external URL can choose
/// the file we write or the program the desktop uses to open the guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    RateLimits,
    AudioKey,
    Registration,
    Themes,
    Soloist,
    SoloistSetup,
}

impl Guide {
    fn section(self) -> (&'static str, &'static str) {
        const HELP: &str = include_str!("../docs/_guide/troubleshooting.md");
        const SOLOIST: &str = include_str!("../docs/_reference/soloist.md");
        let (name, doc, heading, end) = match self {
            Self::RateLimits => (
                "Rate limits",
                HELP,
                "## Spotify is being slow",
                "## The window stays black",
            ),
            Self::AudioKey => (
                "Audio key",
                HELP,
                "## Spotify refused the audio key",
                "## Signing in fails",
            ),
            Self::Registration => (
                "Registration",
                include_str!("../docs/_guide/getting-started.md"),
                "### Register Rustifly",
                "## Enable playback",
            ),
            Self::Themes => (
                "Themes",
                include_str!("../docs/_reference/settings-and-files.md"),
                "## Custom themes",
                "## Spotify Soloist",
            ),
            Self::Soloist => ("Soloist", SOLOIST, "## Setup", ""),
            Self::SoloistSetup => ("Soloist setup", SOLOIST, "## Setup", "## Updates"),
        };
        let start = doc.find(heading).unwrap_or_default();
        let body = &doc[start..];
        let section = if end.is_empty() {
            body
        } else {
            body.split_once(end).map_or(body, |(part, _)| part)
        };
        (name, section.trim())
    }

    fn write(self, folder: &std::path::Path) -> io::Result<std::path::PathBuf> {
        let (name, section) = self.section();
        let path = folder.join(format!("Rustifly - {name}.txt"));
        let mut text = format!("Rustifly  |  {name}\n\n");
        for line in section.lines() {
            if line.starts_with("![") {
                continue;
            }
            let line = if line.starts_with("##") {
                line.split(" {#")
                    .next()
                    .unwrap_or(line)
                    .trim_start_matches('#')
                    .trim()
            } else {
                line
            };
            text.push_str(line);
            text.push('\n');
        }
        fastframe_file::write(&path, text)?;
        Ok(path)
    }

    pub fn open(self, folder: &std::path::Path) -> io::Result<()> {
        open(self.write(folder)?)
    }
}

#[cfg(test)]
mod tests {
    use super::Guide::*;

    #[test]
    fn bundled_guides_open_at_the_requested_section() {
        let temp = std::env::temp_dir().join(format!("rustifly-help-{}", std::process::id()));
        for (guide, heading) in [
            (RateLimits, "Spotify is being slow"),
            (AudioKey, "Spotify refused the audio key"),
            (Registration, "Register Rustifly"),
            (Themes, "Custom themes"),
            (Soloist, "Setup"),
            (SoloistSetup, "Setup"),
        ] {
            let path = guide.write(&temp).unwrap();
            let text = std::fs::read_to_string(path).unwrap();
            assert!(text.lines().nth(2).unwrap().starts_with(heading));
            assert!(text.len() > 300);
        }
        assert!(!SoloistSetup.section().1.contains("## Updates"));
        assert!(Soloist.section().1.contains("## Updates"));
        std::fs::remove_dir_all(temp).unwrap();
    }
}
