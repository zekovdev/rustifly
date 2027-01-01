//! Return idle Windows working pages after a pause or an artwork burst.
//! A single sleeping worker coalesces requests. Waking the UI to do this
//! would immediately fault the renderer's working pages back in.
#[cfg(any(windows, test))]
mod idle {
    use std::time::{Duration, Instant};

    const QUIET: Duration = Duration::from_millis(2400);
    const FRAME_GUARD: Duration = Duration::from_millis(600);
    const PLAYING_GUARD: Duration = Duration::from_millis(50);

    #[derive(Default)]
    pub(super) struct Idle {
        paused: bool,
        worker: bool,
        due: Option<Instant>,
    }

    impl Idle {
        pub(super) fn frame(&mut self, now: Instant, paused: bool, busy: bool) -> bool {
            let changed = self.paused != paused;
            self.paused = paused;
            if changed && !paused {
                self.due = None;
            } else if changed || busy {
                self.due = Some(now + QUIET);
            } else if let Some(due) = &mut self.due {
                // Leave room between the slow ticks of the progress and the
                // meters during playback, 83 ms apart at rest. Scrolling and
                // animation draw faster and keep extending the guard instead.
                let guard = if paused { FRAME_GUARD } else { PLAYING_GUARD };
                *due = (*due).max(now + guard);
            }
            if self.due.is_some() && !self.worker {
                self.worker = true;
                return true;
            }
            false
        }

        // None cancels, zero releases, a positive duration waits for quiet.
        pub(super) fn wake(&mut self, now: Instant) -> Option<Duration> {
            let wait = self.due.map(|due| due.saturating_duration_since(now));
            if wait.is_none_or(|left| left.is_zero()) {
                self.worker = false;
                self.due = None;
            }
            wait
        }
    }

    #[cfg(all(windows, not(test)))]
    pub(super) fn schedule(paused: bool, busy: bool) {
        use std::sync::{LazyLock, Mutex};
        static IDLE: LazyLock<Mutex<Idle>> = LazyLock::new(Mutex::default);
        let lock = || IDLE.lock().unwrap_or_else(|e| e.into_inner());
        if !lock().frame(Instant::now(), paused, busy) {
            return;
        }
        let result = std::thread::Builder::new()
            .name("idle-memory".into())
            .spawn(move || {
                loop {
                    // Never hold the scheduling lock across sleep or a system call.
                    let wait = lock().wake(Instant::now());
                    match wait {
                        None => break,
                        Some(left) if left.is_zero() => {
                            super::give_back();
                            break;
                        }
                        Some(left) => std::thread::sleep(left),
                    }
                }
            });
        if result.is_err() {
            lock().worker = false;
        }
    }

    #[cfg(test)]
    #[test]
    fn one_worker_waits_for_pause_and_still_frames() {
        let t = Instant::now();
        let mut idle = Idle::default();
        assert!(!idle.frame(t, false, false));
        assert!(idle.frame(t, true, false));
        assert!(!idle.frame(t + QUIET, true, false));
        assert_eq!(idle.wake(t + QUIET), Some(FRAME_GUARD));
        assert_eq!(idle.wake(t + QUIET + FRAME_GUARD), Some(Duration::ZERO));
        assert!(!idle.frame(t + QUIET * 2, true, false));
        assert!(idle.frame(t + QUIET * 2, true, true));
        assert!(!idle.frame(t + QUIET * 2, false, false));
        assert_eq!(idle.wake(t + QUIET * 3), None);
    }

    #[cfg(test)]
    #[test]
    fn meters_at_rest_do_not_hold_the_memory_but_animations_do() {
        let t = Instant::now();
        // Milliseconds between frames, and whether the memory goes back.
        for (gap, released) in [(83, true), (33, false), (4, false)] {
            let mut idle = Idle::default();
            assert!(idle.frame(t, false, true));
            let mut last = t;
            while last < t + QUIET {
                last += Duration::from_millis(gap);
                idle.frame(last, false, false);
            }
            let next = last + Duration::from_millis(gap - 1);
            assert_eq!(idle.wake(next) == Some(Duration::ZERO), released, "{gap}");
        }
    }

    #[cfg(test)]
    #[test]
    fn artwork_release_waits_out_a_scroll_during_playback() {
        let t = Instant::now();
        let mut idle = Idle::default();
        assert!(idle.frame(t, false, true));
        assert!(!idle.frame(t + QUIET, false, false));
        assert!(idle.wake(t + QUIET).unwrap() > Duration::ZERO);
        assert_eq!(
            idle.wake(t + QUIET + Duration::from_millis(500)),
            Some(Duration::ZERO)
        );
    }
}

#[cfg(all(windows, not(test)))]
static ARTWORK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn worked() {
    #[cfg(all(windows, not(test)))]
    ARTWORK.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(all(windows, not(test)))]
pub fn frame(ctx: &egui::Context, paused: bool) {
    let artwork = ARTWORK.swap(false, std::sync::atomic::Ordering::Relaxed);
    let busy = artwork
        || (paused
            && ctx.input(|i| {
                i.pointer.any_down()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::MouseWheel { .. }
                                | egui::Event::Key { .. }
                                | egui::Event::PointerButton { .. }
                        )
                    })
            }));
    idle::schedule(paused, busy);
}

#[cfg(all(windows, not(test)))]
fn give_back() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: this process owns the handle. Ask Windows to reclaim idle
    // resident pages without compacting the heap under a process-wide lock.
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
