//! Ties the shortcut, microphone, recognition and pasting together. Runs on the main thread.
use std::{
    fs,
    ops::ControlFlow,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use undertone_core::{
    capsule::{self, Capsule, Mode},
    engine::Context,
    session::{Outcome, Session, State},
    settings::Settings,
    shortcut::{KeyEvent, Shortcut},
    sounds::Cue,
    text::vocabulary,
};
use undertone_windows::{
    input::{caret, clipboard, keyboard, keys},
    microphone::{self, Recording},
    system,
    ui::{
        indicator::Indicator,
        tray::{Item, Tray},
        window::{Event, Window},
    },
};

use crate::{
    files,
    worker::{self, Job, Reply},
};

const FRAME: usize = 1;
const RESTORE_CLIPBOARD: usize = 2;
const END_JOINING: usize = 3;
const HELD: usize = 4;

/// Long enough for a slow app to read the clipboard after Ctrl+V.
const RESTORE_AFTER_MS: u32 = 700;
/// After this pause, the next dictation starts afresh.
const JOIN_WITHIN_MS: u32 = 60_000;
/// How long to wait for the shortcut's own keys to be let go before pasting.
const KEYS_UP_WITHIN: Duration = Duration::from_secs(2);

#[derive(Clone)]
enum Choice {
    CopyLast,
    Language(String),
    Microphone(Option<String>),
    Shortcut(Shortcut),
    Sounds,
    StartWithWindows,
    Vocabulary,
    Quit,
}

struct Listening {
    recording: Recording,
    context: Receiver<Context>,
    since: Instant,
}

struct Finished {
    id: u64,
    text: String,
    before_caret: String,
    since: Instant,
}

struct Borrowed {
    saved: clipboard::Saved,
    version: u32,
}

struct App {
    window: Window,
    tray: Tray,
    indicator: Indicator,
    capsule: Capsule,
    frame_at: Instant,
    settings: Settings,
    languages: Vec<String>,
    jobs: Sender<Job>,
    session: Session,
    /// The shortcut is down, but not yet for long enough to start listening.
    holding: bool,
    listening: Option<Listening>,
    finished: Option<Finished>,
    borrowed: Option<Borrowed>,
}

pub fn run() -> Result<(), String> {
    let text = |e: undertone_windows::Error| e.to_string();
    let window = Window::new().map_err(text)?;
    let tray = Tray::new(window.0).map_err(text)?;
    let settings = Settings::load(&files::settings());
    let (jobs, replies) = worker::start(window.waker());
    keyboard::set_shortcut(settings.shortcut);
    keyboard::watch(window.0, |e| {
        files::log(&format!("keyboard hook failed: {e}"));
        system::error("Undertone could not listen for its shortcut.");
    });
    let mut app = App {
        window,
        tray,
        indicator: Indicator::new().map_err(text)?,
        capsule: Capsule::new(system::animations_off()),
        frame_at: Instant::now(),
        settings,
        languages: Vec::new(),
        jobs,
        session: Session::default(),
        holding: false,
        listening: None,
        finished: None,
        borrowed: None,
    };
    let mut failure = None;
    window.run(|event| {
        if matches!(event, Event::Wake) {
            for reply in replies.try_iter() {
                if let Reply::Broken(e) = reply {
                    failure = Some(e);
                    return ControlFlow::Break(());
                }
                app.reply(reply);
            }
            return ControlFlow::Continue(());
        }
        app.event(event)
    });
    app.give_clipboard_back();
    failure.map_or(Ok(()), Err)
}

impl App {
    fn event(&mut self, event: Event) -> ControlFlow<()> {
        match event {
            Event::Key(KeyEvent::Press) => self.press(),
            Event::Key(KeyEvent::Release) => self.release(),
            Event::Key(KeyEvent::Cancel) => self.cancel(),
            Event::Key(KeyEvent::Input) | Event::Click => self.session.input(),
            Event::Timer(FRAME) => self.frame(),
            Event::Timer(HELD) => {
                if self.stop_holding() {
                    self.listen();
                }
            }
            Event::Timer(RESTORE_CLIPBOARD) => self.give_clipboard_back(),
            Event::Timer(END_JOINING) => {
                self.window.stop_timer(END_JOINING);
                self.window.watch_mouse(false);
                self.session.forget_previous();
            }
            Event::TaskbarRestarted => self.tray.show(),
            Event::Tray => return self.menu(),
            Event::Timer(_) | Event::Wake => {}
        }
        ControlFlow::Continue(())
    }

    fn reply(&mut self, reply: Reply) {
        match reply {
            Reply::Ready { languages } => {
                if !languages.contains(&self.settings.language) {
                    self.settings.language = languages.first().cloned().unwrap_or_default();
                }
                self.languages = languages;
                if !files::settings().exists() {
                    self.save_settings();
                    let shortcut = self.settings.shortcut.label();
                    self.tray.notify(&format!("Ready. Hold {shortcut}, speak, then let go."));
                }
            }
            Reply::Done { id, text, before_caret } => {
                let text = text.unwrap_or_else(|e| {
                    files::log(&format!("dictation failed: {e}"));
                    self.cue(Cue::Error);
                    String::new()
                });
                self.finished = Some(Finished { id, text, before_caret, since: Instant::now() });
                self.deliver();
            }
            Reply::Broken(_) => {}
        }
    }

    fn press(&mut self) {
        let hold = self.settings.shortcut.hold();
        if hold.is_zero() {
            return self.listen();
        }
        self.holding = true;
        self.window.start_timer(HELD, hold.as_millis() as u32);
    }

    /// Whether the shortcut was still waiting to be held long enough.
    fn stop_holding(&mut self) -> bool {
        self.window.stop_timer(HELD);
        std::mem::take(&mut self.holding)
    }

    fn listen(&mut self) {
        keys::keep_menus_closed();
        if self.languages.is_empty() {
            return self.tray.notify("Still starting. Try again in a moment.");
        }
        if !self.session.press(system::foreground_window()) {
            return;
        }
        let (send, context) = mpsc::channel();
        thread::spawn(move || send.send(caret::read()));
        let recording = Recording::start(self.settings.microphone.clone());
        self.listening = Some(Listening { recording, context, since: Instant::now() });
        self.cue(Cue::Start);
        if let Err(e) = self.indicator.place() {
            files::log(&format!("indicator: {e}"));
        }
        self.show(Mode::Listening);
    }

    fn release(&mut self) {
        if self.stop_holding() {
            // Only a tap, which may have moved to a menu.
            return self.session.input();
        }
        let Some(listening) = self.listening.take() else { return };
        let Some(id) = self.session.release(listening.since.elapsed().as_secs_f32()) else {
            listening.recording.discard();
            return self.show(Mode::Hidden);
        };
        self.cue(Cue::Stop);
        self.show(Mode::Transcribing);
        self.window.stop_timer(END_JOINING);
        self.window.watch_mouse(true);
        let vocabulary = fs::read_to_string(files::vocabulary()).unwrap_or_default();
        let _ = self.jobs.send(Job {
            id,
            recording: listening.recording,
            context: listening.context,
            language: self.settings.language.clone(),
            vocabulary: vocabulary::hints(&vocabulary),
        });
    }

    fn cancel(&mut self) {
        self.stop_holding();
        self.session.cancel();
        if let Some(listening) = self.listening.take() {
            listening.recording.discard();
            self.show(Mode::Hidden);
        }
    }

    /// Pastes the finished text once the shortcut's keys are up. Called again on every frame until then.
    fn deliver(&mut self) {
        let Some(finished) = &self.finished else { return };
        let held = keys::modifier_held();
        if held && finished.since.elapsed() < KEYS_UP_WITHIN {
            return;
        }
        let Some(done) = self.finished.take() else { return };
        self.show(Mode::Hidden);
        self.window.start_timer(END_JOINING, JOIN_WITHIN_MS);
        match self.session.transcript(done.id, &done.text, system::foreground_window(), &done.before_caret) {
            Outcome::Paste(text) => self.paste(&text, held),
            Outcome::Keep => self.tray.notify("You moved on, so nothing was pasted. Use Copy last dictation."),
            Outcome::Nothing => {}
        }
    }

    fn paste(&mut self, text: &str, held: bool) {
        // Two quick dictations: the clipboard still holds the first one, not something of the user's.
        let earlier = self.borrowed.take().filter(|b| b.version == clipboard::version()).map(|b| b.saved);
        let saved = earlier.map_or_else(|| clipboard::save(self.window.0), Ok);
        if let Err(e) = clipboard::set_text(self.window.0, text) {
            files::log(&format!("clipboard: {e}"));
            return self.tray.notify("Another app is using the clipboard. Use Copy last dictation.");
        }
        let version = clipboard::version();
        if held || !keys::paste() {
            return self.tray.notify("Press Ctrl+V to paste your dictation.");
        }
        if let Ok(saved) = saved {
            self.borrowed = Some(Borrowed { saved, version });
            self.window.start_timer(RESTORE_CLIPBOARD, RESTORE_AFTER_MS);
        }
    }

    fn give_clipboard_back(&mut self) {
        self.window.stop_timer(RESTORE_CLIPBOARD);
        // Leave it alone if someone has copied something since.
        if let Some(borrowed) = self.borrowed.take().filter(|b| b.version == clipboard::version())
            && let Err(e) = clipboard::restore(self.window.0, &borrowed.saved)
        {
            files::log(&format!("clipboard not restored: {e}"));
        }
    }

    fn show(&mut self, mode: Mode) {
        if !self.capsule.visible() {
            self.frame_at = Instant::now();
        }
        self.capsule.set_mode(mode);
        self.window.start_timer(FRAME, 15);
    }

    fn frame(&mut self) {
        if self.listening.as_ref().is_some_and(|l| l.recording.failed()) {
            self.microphone_failed();
        }
        let level = self.listening.as_ref().map_or(0.0, |l| capsule::level(l.recording.loudness()));
        let elapsed = self.frame_at.elapsed().as_secs_f32().min(0.1);
        self.frame_at = Instant::now();
        self.capsule.advance(elapsed, level);
        self.indicator.draw(&self.capsule);
        self.deliver();
        if !self.capsule.visible() && self.finished.is_none() && self.session.state() == State::Idle {
            self.window.stop_timer(FRAME);
        }
    }

    fn microphone_failed(&mut self) {
        let Some(listening) = self.listening.take() else { return };
        self.session.cancel();
        self.show(Mode::Hidden);
        self.cue(Cue::Error);
        // Already stopped, so this does not wait.
        if let Err(e) = listening.recording.finish() {
            files::log(&format!("microphone: {e}"));
        }
        self.tray.notify("The microphone is not available. Check Settings > Privacy & security > Microphone.");
    }

    fn cue(&self, cue: Cue) {
        if self.settings.sounds {
            system::play(cue);
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.settings.save(&files::settings()) {
            files::log(&format!("settings not saved: {e}"));
        }
    }

    fn menu(&mut self) -> ControlFlow<()> {
        let s = &self.settings;
        let languages = self
            .languages
            .iter()
            .map(|code| Item::choice(language_name(code), *code == s.language, Choice::Language(code.clone())));
        let mut microphones = vec![Item::choice("Windows default", s.microphone.is_none(), Choice::Microphone(None))];
        microphones.extend(
            microphone::devices()
                .unwrap_or_default()
                .into_iter()
                .map(|d| Item::choice(d.name, s.microphone.as_ref() == Some(&d.id), Choice::Microphone(Some(d.id)))),
        );
        let shortcuts = Shortcut::ALL.map(|k| Item::choice(k.label(), k == s.shortcut, Choice::Shortcut(k)));
        let items = [
            Item::Action {
                label: "Copy last dictation".into(),
                checked: false,
                enabled: self.session.last_transcript().is_some(),
                value: Choice::CopyLast,
            },
            Item::Separator,
            Item::Submenu { label: "Language".into(), items: languages.collect() },
            Item::Submenu { label: "Microphone".into(), items: microphones },
            Item::Submenu { label: "Hold to talk".into(), items: shortcuts.into() },
            Item::action("Vocabulary…", Choice::Vocabulary),
            Item::Separator,
            Item::choice("Sounds", s.sounds, Choice::Sounds),
            Item::choice("Start with Windows", system::starts_with_windows(), Choice::StartWithWindows),
            Item::Separator,
            Item::action("Quit", Choice::Quit),
        ];
        match self.tray.menu(&items) {
            Ok(Some(choice)) => return self.choose(choice),
            Ok(None) => {}
            Err(e) => files::log(&format!("menu: {e}")),
        }
        ControlFlow::Continue(())
    }

    fn choose(&mut self, choice: Choice) -> ControlFlow<()> {
        match choice {
            Choice::Quit => return ControlFlow::Break(()),
            Choice::CopyLast => {
                if let Some(text) = self.session.last_transcript()
                    && let Err(e) = clipboard::set_text(self.window.0, text)
                {
                    files::log(&format!("clipboard: {e}"));
                }
            }
            Choice::Vocabulary => system::open(&files::vocabulary()),
            Choice::StartWithWindows => {
                if let Err(e) = system::set_starts_with_windows(!system::starts_with_windows()) {
                    files::log(&format!("start with Windows: {e}"));
                }
            }
            Choice::Language(code) => self.settings.language = code,
            Choice::Microphone(id) => self.settings.microphone = id,
            Choice::Sounds => self.settings.sounds = !self.settings.sounds,
            Choice::Shortcut(shortcut) => {
                self.settings.shortcut = shortcut;
                keyboard::set_shortcut(shortcut);
            }
        }
        self.save_settings();
        ControlFlow::Continue(())
    }
}

fn language_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "ru" => "Русский",
        "uk" => "Українська",
        other => other,
    }
}
