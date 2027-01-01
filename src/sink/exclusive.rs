//! The audio thread owns COM, the endpoint and its entire callback lifetime.
use super::{MixerRender, Render};
use std::ffi::c_void;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

unsafe extern "C" {
    fn rustifly_exclusive(
        context: *mut c_void,
        fill: unsafe extern "C" fn(*mut c_void, *mut f32, u32) -> i32,
    ) -> i32;
}

struct Job {
    render: MixerRender,
    ready: Option<mpsc::SyncSender<()>>,
    stop: Arc<AtomicBool>,
}

unsafe extern "C" fn fill(context: *mut c_void, samples: *mut f32, count: u32) -> i32 {
    // SAFETY: The native function is synchronous on the worker thread and
    // returns before the stack-owned job is dropped. It never retains pointers.
    let job = unsafe { &mut *context.cast::<Job>() };
    if job.stop.load(Ordering::Acquire) {
        return 0;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(ready) = job.ready.take() {
            return i32::from(ready.send(()).is_ok());
        }
        if samples.is_null() || count == 0 || count > 88200 {
            return 0;
        }
        // SAFETY: the C++ owner supplies its entire exclusive scratch vector.
        job.render
            .render(unsafe { std::slice::from_raw_parts_mut(samples, count as usize) });
        1
    }))
    .unwrap_or(0)
}

pub(super) struct Stream {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Stream {
    pub(super) fn open(mut render: MixerRender) -> Option<Self> {
        render.configure(44100, 2);
        let (ready, rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let mut job = Job {
            render,
            ready: Some(ready),
            stop: stop.clone(),
        };
        let worker = thread::Builder::new()
            .name("wasapi-output".into())
            .spawn(move || {
                // SAFETY: job and its data outlive every synchronous callback.
                let hr = unsafe { rustifly_exclusive((&raw mut job).cast(), fill) };
                if hr < 0 {
                    log::warn!("Exclusive output unavailable ({hr:#x}), using shared output");
                }
            })
            .ok()?;
        let mut stream = Self {
            stop,
            worker: Some(worker),
        };
        if let Err(error) = rx.recv_timeout(Duration::from_secs(3)) {
            stream.stop.store(true, Ordering::Release);
            if matches!(error, mpsc::RecvTimeoutError::Timeout) {
                // A driver stuck in Initialize must not block opening shared
                // output. The worker owns the job and sees stop before filling.
                stream.worker.take();
            }
            return None;
        }
        Some(stream)
    }
    pub(super) fn failed(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
