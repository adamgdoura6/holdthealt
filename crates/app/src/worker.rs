//! Recognition on a thread of its own, so the capsule keeps moving.
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use holdthealt_core::{
    engine::{Context, DEFAULT_BEAM, Engine, SAMPLE_RATE},
    languages::{self, Language},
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

pub enum Order {
    /// Loads the language's pack, if it is not the one in use.
    Use(Language),
    Dictate(Job),
}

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
    Ready,
    /// The languages that come with the app could not be loaded.
    Broken(String),
    /// A downloaded pack could not be loaded.
    Unusable(Language),
    Downloaded {
        pack: &'static str,
        result: Result<(), String>,
    },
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

/// Sends replies to the main thread.
#[derive(Clone)]
pub struct Outbox {
    replies: Sender<Reply>,
    waker: Waker,
}

impl Outbox {
    pub fn new(waker: Waker) -> (Outbox, Receiver<Reply>) {
        let (replies, inbox) = mpsc::channel();
        (Outbox { replies, waker }, inbox)
    }

    pub fn send(&self, reply: Reply) {
        let _ = self.replies.send(reply);
        self.waker.wake();
    }
}

pub fn start(outbox: Outbox) -> Sender<Order> {
    let (orders, inbox) = mpsc::channel();
    thread::spawn(move || {
        let mut loaded: Option<(&str, Engine)> = None;
        for order in inbox {
            match order {
                Order::Use(language) => {
                    let pack = language.pack.name;
                    if loaded.as_ref().is_some_and(|(name, _)| *name == pack) {
                        continue;
                    }
                    loaded = None; // frees its memory first
                    match load(language) {
                        Ok(engine) => {
                            loaded = Some((pack, engine));
                            outbox.send(Reply::Ready);
                        }
                        Err(e) => {
                            files::log(&format!("{pack} not loaded: {e}"));
                            let included = languages::find(languages::DEFAULT).is_some_and(|l| l.pack.name == pack);
                            outbox.send(if included { Reply::Broken(e) } else { Reply::Unusable(language) });
                        }
                    }
                }
                Order::Dictate(job) => match &loaded {
                    Some((_, engine)) => dictate(engine, job, &outbox),
                    None => {
                        job.recording.discard();
                        outbox.send(Reply::Done(Done {
                            id: job.id,
                            text: Err("no language is loaded".into()),
                            before_caret: String::new(),
                            before_caret_now: String::new(),
                        }));
                    }
                },
            }
        }
    });
    orders
}

fn load(language: Language) -> Result<Engine, String> {
    let start = Instant::now();
    // Half of the logical processors is roughly the real cores; more than four hardly helps.
    let threads = (thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 4);
    let model = files::model(&language.pack.file());
    let engine = Engine::load(&model, &files::model("silero_vad.onnx"), threads, DEFAULT_BEAM)?;
    files::log(&format!(
        "model loaded in {} ms, {threads} threads, {}",
        start.elapsed().as_millis(),
        language.pack.name
    ));
    Ok(engine)
}

fn dictate(engine: &Engine, job: Job, outbox: &Outbox) {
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
            outbox.send(Reply::Live { id: job.id, text, place, before_caret: context.before_caret.clone() });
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
    outbox.send(Reply::Done(Done { id: job.id, text, before_caret: context.before_caret, before_caret_now }));
}
