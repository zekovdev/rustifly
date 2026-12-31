//! Windows offline measurement fixture. Driven by tools/perf/bench.py.
//! No login, desktop integration, real profile, or screenshot repaint loop.
#[cfg(not(all(windows, feature = "demo")))]
fn main() {
    eprintln!("Requires Windows and --features demo");
}

#[cfg(all(windows, feature = "demo"))]
fn main() -> eframe::Result<()> {
    probe::run()
}

#[cfg(all(windows, feature = "demo"))]
mod probe {
    use eframe::glow::HasContext;
    use rustifly::{
        app::{App, AppOptions},
        backend::Waker,
        demo,
        model::Page,
        paths::AppDirs,
    };
    use std::{
        io::Write,
        path::PathBuf,
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    #[derive(Default)]
    struct Frame {
        step: usize,
        begin: u128,
        built: u128,
        issued: u128,
        atlas: usize,
        icons: usize,
        covers: usize,
        other: usize,
        decoded: usize,
        pending: bool,
    }

    struct Probe {
        app: Option<Box<App>>,
        start: Instant,
        begin: Instant,
        end: Duration,
        mode: String,
        step: usize,
        next: Duration,
        frames: Arc<Mutex<Vec<Frame>>>,
    }

    impl eframe::App for Probe {
        fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
            let time = self.start.elapsed();
            if matches!(
                self.mode.as_str(),
                "playing" | "soak" | "karaoke" | "motion"
            ) {
                raw.focused = true;
                if let Some(viewport) = raw.viewports.get_mut(&raw.viewport_id) {
                    viewport.focused = Some(true);
                }
            }
            if matches!(self.mode.as_str(), "scroll" | "motion") && time.as_secs() >= 2 {
                let dy = if time.as_secs().is_multiple_of(2) {
                    -12.
                } else {
                    12.
                };
                raw.events
                    .push(egui::Event::PointerMoved(egui::pos2(860., 540.)));
                raw.events.push(egui::Event::MouseWheel {
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., dy),
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }

        fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
            self.begin = Instant::now();
            let elapsed = self.begin - self.start;
            if elapsed >= self.end {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.request_repaint_after(self.end - elapsed);
            let Some(app) = &mut self.app else { return };
            if matches!(self.mode.as_str(), "playing" | "soak" | "karaoke") {
                // Repeat a section of the demo timeline before the sample
                // track ends. No extra repaints, network traffic or sound.
                let remote = app.remote.as_mut().expect("offline player");
                if remote.received_at.elapsed() >= Duration::from_secs(30) {
                    remote.state.progress_ms = Some(83_000);
                    remote.received_at = self.begin;
                }
                assert!(remote.state.is_playing);
            }
            if matches!(self.mode.as_str(), "scroll" | "motion") && elapsed.as_secs() >= 2 {
                ctx.request_repaint();
            }
            if self.mode == "stress" && self.step < 200 {
                if elapsed >= self.next {
                    self.step += 1;
                    self.next = elapsed + Duration::from_millis(250);
                    let pages = [
                        "liked",
                        "albums",
                        "playlist:pl1",
                        "artist:art0",
                        "top-songs",
                        "search",
                        "queue",
                        "settings",
                        "artists",
                        "home",
                    ];
                    if self.step.is_multiple_of(2) {
                        let mut keys: Vec<_> = app.track_cache.keys().collect();
                        keys.sort_unstable();
                        let track = app.track_cache[keys[(self.step / 2) % keys.len()]].clone();
                        let remote = app.remote.as_mut().expect("offline player");
                        remote.state.item = Some(rustifly::api::models::PlayableItem::Track(track));
                        remote.received_at = Instant::now();
                    }
                    app.open(Page::decode(pages[(self.step - 1) % pages.len()]).unwrap());
                }
                ctx.request_repaint_after(self.next - elapsed);
            }
            app.background_frame(ctx);
        }

        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            if let Some(app) = &mut self.app {
                app.frame_ui(ui);
            }
            let start = self.start;
            let mut row = Frame {
                pending: ui
                    .ctx()
                    .loaders()
                    .image
                    .lock()
                    .iter()
                    .any(|l| l.has_pending())
                    || ui
                        .ctx()
                        .loaders()
                        .bytes
                        .lock()
                        .iter()
                        .any(|l| l.has_pending()),
                step: self.step,
                begin: (self.begin - start).as_micros(),
                built: start.elapsed().as_micros(),
                ..Frame::default()
            };
            for (id, m) in ui.ctx().tex_manager().read().allocated() {
                let n = m.bytes_used();
                if *id == egui::TextureId::default() {
                    row.atlas += n
                } else if m.name.ends_with(".svg") {
                    row.icons += n
                } else if m.name.starts_with("http") {
                    row.covers += n
                } else {
                    row.other += n
                }
            }
            row.decoded = ui
                .ctx()
                .loaders()
                .image
                .lock()
                .iter()
                .map(|l| l.byte_size())
                .sum();
            let frames = self.frames.clone();
            ui.ctx().debug_painter().add(egui::PaintCallback {
                rect: ui.ctx().content_rect(),
                callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_, _| {
                    let issued = start.elapsed().as_micros();
                    frames.lock().unwrap().push(Frame { issued, ..row });
                })),
            });
        }
    }

    pub fn run() -> eframe::Result<()> {
        let start = Instant::now();
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros();
        let args: Vec<_> = std::env::args().collect();
        let mode = args[1].clone();
        let base = PathBuf::from(&args[2]);
        let end = Duration::from_secs(args[3].parse().unwrap());
        let frames = Arc::new(Mutex::new(Vec::with_capacity(if end.as_secs() > 300 {
            40000
        } else {
            4096
        })));
        let mut options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_decorations(false)
                .with_inner_size([1920., 1032.])
                .with_taskbar(false),
            persist_window: false,
            persistence_path: Some(base.join("probe.ron")),
            ..Default::default()
        };
        if mode == "required" {
            options.glow_options.hardware_acceleration =
                eframe::egui_glow::HardwareAcceleration::Required;
        }
        let mut app = None;
        let waker = Waker::default();
        if !matches!(mode.as_str(), "empty" | "required" | "bare") {
            let dirs = AppDirs {
                config: base.join("config"),
                state: base.join("state"),
                cache: base.join("cache"),
            };
            dirs.ensure().unwrap();
            rustifly::emoji::install(true);
            rustifly::window::set_fixed_size(true);
            let opts = AppOptions {
                media_controls: false,
                tray: false,
                autostart: false,
                restore_sign_in: false,
            };
            let mut a = Box::new(App::new(&waker, dirs, Default::default(), opts));
            demo::populate(&mut a);
            demo::apply_flags(
                &mut a,
                Some("home"),
                Some(if matches!(mode.as_str(), "lyrics" | "karaoke") {
                    "soloist-audio,focus,lyrics"
                } else {
                    "soloist-audio,focus"
                }),
            );
            if mode == "pause" {
                a.remote.as_mut().unwrap().state.is_playing = false;
            }
            app = Some(a);
        }
        let rows = frames.clone();
        let renderer = Arc::new(Mutex::new(String::new()));
        let version = renderer.clone();
        if matches!(mode.as_str(), "bare" | "data") {
            std::thread::sleep(end);
            std::hint::black_box(&app);
        } else {
            eframe::run_native(
                "Rustifly probe",
                options,
                Box::new(move |cc| {
                    let gl = cc.gl.as_ref().unwrap();
                    // SAFETY: eframe makes this context current on the creator thread.
                    *version.lock().unwrap() =
                        unsafe { gl.get_parameter_string(eframe::glow::RENDERER) };
                    if let Some(a) = &mut app {
                        a.attach(&cc.egui_ctx);
                    }
                    Ok(Box::new(Probe {
                        app,
                        mode,
                        start,
                        begin: start,
                        end,
                        step: 0,
                        next: Duration::from_secs(6),
                        frames,
                    }))
                }),
            )?;
        }
        let mut out = std::io::BufWriter::new(std::fs::File::create(&args[4]).unwrap());
        writeln!(
            out,
            "step,begin_us,built_us,issued_us,atlas,icons,covers,other,decoded,pending,epoch_us,renderer"
        )
        .unwrap();
        let renderer = renderer.lock().unwrap();
        for r in rows.lock().unwrap().iter() {
            writeln!(
                out,
                "{},{},{},{},{},{},{},{},{},{},{},{}",
                r.step,
                r.begin,
                r.built,
                r.issued,
                r.atlas,
                r.icons,
                r.covers,
                r.other,
                r.decoded,
                u8::from(r.pending),
                epoch,
                *renderer
            )
            .unwrap();
        }
        out.flush().unwrap();
        Ok(())
    }
}
