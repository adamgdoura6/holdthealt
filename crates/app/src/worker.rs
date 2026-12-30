//! Recognition on a thread of its own, so the capsule keeps moving.
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use undertone_core::engine::{Context, DEFAULT_BEAM, Engine, SAMPLE_RATE};
use undertone_windows::{microphone::Recording, ui::window::Waker};

use crate::files;

pub struct Job {
    pub id: u64,
    pub recording: Recording,
    pub context: Receiver<Context>,
    pub language: String,
    pub vocabulary: Vec<String>,
}

pub enum Reply {
    Ready {
        languages: Vec<String>,
    },
    /// The model could not be loaded.
    Broken(String),
    Done {
        id: u64,
        text: Result<String, String>,
        before_caret: String,
    },
}

pub fn start(waker: Waker) -> (Sender<Job>, Receiver<Reply>) {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (outbox, replies) = mpsc::channel();
    thread::spawn(move || {
        let send = |reply| {
            let _ = outbox.send(reply);
            waker.wake();
        };
        let start = Instant::now();
        // Half of the logical processors is roughly the real cores; more than four hardly helps.
        let threads = (thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 4);
        let engine = match Engine::load(
            &files::model("en-ru-uk.tzf"),
            &files::model("silero_vad.onnx"),
            threads,
            DEFAULT_BEAM,
        ) {
            Ok(engine) => engine,
            Err(e) => return send(Reply::Broken(e)),
        };
        files::log(&format!("model loaded in {} ms, {threads} threads", start.elapsed().as_millis()));
        send(Reply::Ready { languages: engine.languages() });
        for job in inbox {
            // First, so the microphone is let go as soon as the user is done.
            let delay = job.recording.delay();
            let samples = job.recording.finish();
            let context = job.context.recv_timeout(Duration::from_millis(300)).unwrap_or_default();
            let text = samples.and_then(|samples| {
                let start = Instant::now();
                let text = engine.transcribe(&samples, &job.language, &context, &job.vocabulary);
                let seconds = samples.len() as f32 / SAMPLE_RATE as f32;
                files::log(&format!(
                    "{seconds:.1} s of speech took {} ms, microphone started in {delay} ms",
                    start.elapsed().as_millis()
                ));
                text
            });
            send(Reply::Done { id: job.id, text, before_caret: context.before_caret });
        }
    });
    (jobs, replies)
}
