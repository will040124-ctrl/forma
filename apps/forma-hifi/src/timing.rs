//! Opt-in timing marks. File I/O stays off both the UI and audio threads.

use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use serde::Serialize;

#[derive(Serialize)]
struct Mark {
    event: &'static str,
    since_start_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_ms: Option<f64>,
}

pub(crate) struct Timing {
    start: Instant,
    sink: mpsc::Sender<Mark>,
    playback: Option<(&'static str, Instant)>,
    stage_frame: Option<(Instant, &'static str)>,
}

impl Timing {
    pub(crate) fn open(path: PathBuf, start: Instant) -> Self {
        let (sink, marks) = mpsc::channel::<Mark>();
        std::thread::spawn(move || {
            let Ok(file) = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            else {
                return;
            };
            let mut writer = BufWriter::new(file);
            while let Ok(mark) = marks.recv() {
                if serde_json::to_writer(&mut writer, &mark).is_err()
                    || writer.write_all(b"\n").is_err()
                    || writer.flush().is_err()
                {
                    break;
                }
            }
        });
        Self {
            start,
            sink,
            playback: None,
            stage_frame: None,
        }
    }

    pub(crate) fn event(&self, event: &'static str) {
        self.mark(event, Instant::now(), None);
    }

    /// Wall time between consecutive render callbacks for the same scene.
    /// A mode change, pause or hidden window must not span two samples.
    pub(crate) fn stage_frame(&mut self, event: Option<&'static str>) {
        let now = Instant::now();
        let last = std::mem::replace(&mut self.stage_frame, event.map(|name| (now, name)));
        if let (Some((last, previous)), Some(name)) = (last, event)
            && name == previous
        {
            self.mark(
                name,
                now,
                Some(now.duration_since(last).as_secs_f64() * 1_000.0),
            );
        }
    }

    pub(crate) fn playback_requested(&mut self, event: &'static str, at: Instant) {
        self.playback = Some((event, at));
    }

    pub(crate) fn output_started(&mut self, at: Instant) {
        if let Some((event, requested)) = self.playback
            && let Some(elapsed) = at.checked_duration_since(requested)
        {
            self.playback = None;
            self.mark(event, at, Some(elapsed.as_secs_f64() * 1_000.0));
        }
    }

    fn mark(&self, event: &'static str, at: Instant, elapsed_ms: Option<f64>) {
        let _ = self.sink.send(Mark {
            event,
            since_start_ms: at.saturating_duration_since(self.start).as_secs_f64() * 1_000.0,
            elapsed_ms,
        });
    }
}
