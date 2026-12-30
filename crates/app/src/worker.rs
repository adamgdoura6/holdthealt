//! Recognition on a thread of its own, so the capsule keeps moving.
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use holdthealt_core::{
    engine::{Context, DEFAULT_BEAM, Engine, SAMPLE_RATE},
    live::{Live, LiveText},
};
use holdthealt_windows::{
    input::caret::{self, Place},
    microphone::Recording,
    ui::window::Waker,
};

use crate::files;

/// How often to listen for new words.
const STEP: Duration = Duration::from_millis(100);

/// Handed over when listening starts.
pub struct Job {
    pub id: u64,
    pub recording: Recording,
    pub field: Receiver<(Place, Context)>,
    pub language: String,
    pub vocabulary: Vec<String>,
    /// Whether to send words while the user speaks.
    pub live: bool,
    /// Says when the user is done. Dropping the sender drops the dictation.
    pub done: Receiver<()>,
}

pub enum Reply {
    Ready {
        languages: Vec<String>,
    },
    /// The model could not be loaded.
    Broken(String),
    Live {
        id: u64,
        text: LiveText,
        place: Place,
        before_caret: String,
    },
    Done(Done),
}

pub struct Done {
    pub id: u64,
    pub text: Result<String, String>,
    pub before_caret: String,
    /// The same, read again after the last live words were typed.
    pub before_caret_now: String,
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
            dictate(&engine, job, &send);
        }
    });
    (jobs, replies)
}

fn dictate(engine: &Engine, job: Job, send: &impl Fn(Reply)) {
    let (place, context) = job.field.recv_timeout(Duration::from_millis(400)).unwrap_or_default();
    let mut live = (job.live && place != Place::Secret)
        .then(|| Live::new(engine, &job.language, &context, &job.vocabulary).ok())
        .flatten();
    let (mut heard, mut busy) = (0, Duration::ZERO);
    loop {
        match job.done.recv_timeout(STEP) {
            Ok(()) => break,
            Err(RecvTimeoutError::Disconnected) if job.recording.meter().failed() => {
                if let Err(e) = job.recording.finish() {
                    files::log(&format!("microphone: {e}"));
                }
                return;
            }
            Err(RecvTimeoutError::Disconnected) => return job.recording.discard(),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(live) = &mut live else { continue };
        let samples = job.recording.since(heard);
        heard += samples.len();
        let start = Instant::now();
        let text = live.push(&samples);
        busy += start.elapsed();
        if let Some(text) = text {
            send(Reply::Live { id: job.id, text, place, before_caret: context.before_caret.clone() });
        }
    }
    let text = job.recording.finish().and_then(|samples| {
        let start = Instant::now();
        let text = engine.transcribe(&samples, &job.language, &context, &job.vocabulary);
        files::log(&format!(
            "{:.1} s of speech took {} ms, live words {} ms",
            samples.len() as f32 / SAMPLE_RATE as f32,
            start.elapsed().as_millis(),
            busy.as_millis()
        ));
        text
    });
    let before_caret_now = if live.is_some() { caret::read().1.before_caret } else { String::new() };
    send(Reply::Done(Done { id: job.id, text, before_caret: context.before_caret, before_caret_now }));
}
