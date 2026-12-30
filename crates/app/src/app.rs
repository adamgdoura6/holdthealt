//! Ties the shortcut, microphone, recognition and pasting together. Runs on the main thread.
use std::{
    fs,
    ops::ControlFlow,
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};

use holdthealt_core::{
    capsule::{self, Capsule, Mode},
    languages::{self, Language},
    live::LiveText,
    session::{Outcome, Session, State},
    settings::Settings,
    shortcut::{KeyEvent, Shortcut},
    sounds::Cue,
    text::{
        edit::{Edit, still_there},
        vocabulary,
    },
};
use holdthealt_windows::{
    input::{
        caret::{self, Place},
        clipboard, keyboard,
        keys::{self, Key},
    },
    microphone::{self, Meter, Recording},
    system,
    ui::{
        indicator::Indicator,
        tray::{Item, Tray},
        window::{Event, Window},
    },
};

use crate::{
    files,
    languages::Downloads,
    worker::{self, Done, Job, Order, Outbox, Reply},
};

const FRAME: usize = 1;
const RESTORE_CLIPBOARD: usize = 2;
const END_JOINING: usize = 3;
const HELD: usize = 4;

/// Long enough for a slow app to read the clipboard after Ctrl+V.
const RESTORE_AFTER_MS: u32 = 700;
/// After this pause, the next dictation starts afresh.
const JOIN_WITHIN_MS: u32 = 60_000;
/// Live corrections longer than this are left to the final text.
const MOST_ERASED_LIVE: usize = 40;
/// How long to wait for the shortcut's own keys to be let go before pasting.
const KEYS_UP_WITHIN: Duration = Duration::from_secs(2);

#[derive(Clone)]
enum Choice {
    CopyLast,
    Language(Language),
    Microphone(Option<String>),
    Shortcut(Shortcut),
    Sounds,
    LiveWords,
    StartWithWindows,
    Vocabulary,
    Quit,
}

struct Listening {
    meter: Meter,
    /// Sending on it asks for the final text; dropping it drops the dictation.
    done: Sender<()>,
    since: Instant,
}

struct Finished {
    done: Done,
    since: Instant,
}

/// Live words of this dictation.
#[derive(Default)]
struct Typed {
    text: String,
    /// The user clicked somewhere, so the caret may have moved.
    stopped: bool,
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
    ready: bool,
    downloads: Downloads,
    orders: Sender<Order>,
    session: Session,
    /// The shortcut is down, but not yet for long enough to start listening.
    holding: bool,
    listening: Option<Listening>,
    finished: Option<Finished>,
    typed: Typed,
    borrowed: Option<Borrowed>,
}

pub fn run() -> Result<(), String> {
    let text = |e: holdthealt_windows::Error| e.to_string();
    let window = Window::new().map_err(text)?;
    let tray = Tray::new(window.0).map_err(text)?;
    let mut settings = Settings::load(&files::settings());
    let chosen = std::mem::replace(&mut settings.language, languages::DEFAULT.into());
    let (outbox, replies) = Outbox::new(window.waker());
    keyboard::set_shortcut(settings.shortcut);
    keyboard::watch(window.0, |e| {
        files::log(&format!("keyboard hook failed: {e}"));
        system::error("HoldTheAlt could not listen for its shortcut.");
    });
    let mut app = App {
        window,
        tray,
        indicator: Indicator::new().map_err(text)?,
        capsule: Capsule::new(system::animations_off()),
        frame_at: Instant::now(),
        settings,
        ready: false,
        downloads: Downloads::new(outbox.clone()),
        orders: worker::start(outbox),
        session: Session::default(),
        holding: false,
        listening: None,
        finished: None,
        typed: Typed::default(),
        borrowed: None,
    };
    let chosen = [&chosen, languages::DEFAULT].into_iter().find_map(languages::find);
    if let Some(language) = chosen {
        app.choose_language(language);
    }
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
            Event::Key(KeyEvent::Press, _) => self.press(),
            Event::Key(KeyEvent::Release, _) => self.release(),
            Event::Key(KeyEvent::Cancel, replay) => self.cancel(replay),
            Event::Key(KeyEvent::Input, _) => self.session.input(),
            Event::Click => self.click(),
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
            Event::Quit => return ControlFlow::Break(()),
            Event::Timer(_) | Event::Wake => {}
        }
        ControlFlow::Continue(())
    }

    fn reply(&mut self, reply: Reply) {
        match reply {
            Reply::Ready => {
                self.ready = true;
                if !files::settings().exists() {
                    self.save_settings();
                    let shortcut = self.settings.shortcut.label();
                    self.tray.notify(&format!("Ready. Hold {shortcut}, speak, then let go."));
                }
            }
            Reply::Unusable(language) => {
                let _ = fs::remove_file(files::downloaded_model(&language.pack.file()));
                self.use_included();
                self.save_settings();
                self.tray.notify(&format!("{} is damaged. Choose it again to download it anew.", language.name));
            }
            Reply::Downloaded { pack, result } => {
                if let Err(e) = &result {
                    files::log(&format!("download of {pack} failed: {e}"));
                }
                let Some(language) = self.downloads.finished(pack) else { return };
                if result.is_err() {
                    let name = language.name;
                    return self
                        .tray
                        .notify(&format!("{name} could not be downloaded. Check your connection and try again."));
                }
                self.choose_language(language);
                self.save_settings();
                self.tray.notify(&format!("{} is ready.", language.name));
            }
            Reply::Live { id, text, place, before_caret }
                if id == self.session.id() && self.session.state() != State::Idle =>
            {
                self.live(&text, place, &before_caret)
            }
            Reply::Done(done) => {
                if let Err(e) = &done.text {
                    files::log(&format!("dictation failed: {e}"));
                    self.cue(Cue::Error);
                }
                self.finished = Some(Finished { done, since: Instant::now() });
                self.deliver();
            }
            Reply::Live { .. } => {}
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
        keyboard::take_keys();
        if !self.ready {
            return self.tray.notify("Still starting. Try again in a moment.");
        }
        if !self.session.press(system::foreground_window()) {
            return;
        }
        self.typed = Typed::default();
        let (send, field) = mpsc::channel();
        thread::spawn(move || send.send(caret::read()));
        let recording = Recording::start(self.settings.microphone.clone());
        let (done, wait) = mpsc::channel();
        self.listening = Some(Listening { meter: recording.meter(), done, since: Instant::now() });
        let vocabulary = fs::read_to_string(files::vocabulary()).unwrap_or_default();
        let _ = self.orders.send(Order::Dictate(Job {
            id: self.session.id(),
            recording,
            field,
            language: self.settings.language.clone(),
            vocabulary: vocabulary::hints(&vocabulary),
            live: self.settings.live_words,
            done: wait,
        }));
        self.window.stop_timer(END_JOINING);
        self.window.watch_mouse(true);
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
        if self.session.release(listening.since.elapsed().as_secs_f32()).is_none() {
            return self.end();
        }
        let _ = listening.done.send(());
        self.cue(Cue::Stop);
        self.show(Mode::Transcribing);
    }

    fn cancel(&mut self, replay: Option<Key>) {
        self.stop_holding();
        if self.listening.take().is_some() {
            if self.session.undisturbed(system::foreground_window()) && !self.typed.stopped {
                let typed = std::mem::take(&mut self.typed.text);
                keys::type_edit(&Edit::between(&typed, ""));
            }
            self.end();
        }
        self.session.cancel();
        if let Some(key) = replay {
            keyboard::give_keys_back(key);
        }
    }

    fn click(&mut self) {
        // Clicking into a field while speaking is fine, as long as nothing was typed elsewhere yet.
        if self.session.state() == State::Recording && self.typed.text.is_empty() {
            self.typed.stopped = true;
        } else {
            self.session.input();
        }
    }

    /// Closes the capsule and its words, and keeps joining possible for a while.
    fn end(&mut self) {
        self.say("");
        self.show(Mode::Hidden);
        self.window.start_timer(END_JOINING, JOIN_WITHIN_MS);
    }

    fn say(&mut self, text: &str) {
        if let Err(e) = self.indicator.say(text) {
            files::log(&format!("words: {e}"));
        }
    }

    /// Types the words that have settled, or shows them all above the capsule if they cannot go at the caret.
    fn live(&mut self, text: &LiveText, place: Place, before_caret: &str) {
        let undisturbed = self.session.undisturbed(system::foreground_window());
        if place != Place::Writable || self.typed.stopped || !undisturbed {
            return self.say(&text.all);
        }
        if text.steady.is_empty() {
            return;
        }
        let wanted = self.session.fit(&text.steady, before_caret);
        let edit = Edit::between(&self.typed.text, &wanted);
        // A bigger change waits for the final text, which is checked before anything is deleted.
        if edit.erase <= MOST_ERASED_LIVE && !keys::modifier_held() && keys::type_edit(&edit) {
            self.typed.text = wanted;
        }
    }

    /// Puts the final text in place once the shortcut's keys are up. Called again on every frame until then.
    fn deliver(&mut self) {
        let Some(finished) = &self.finished else { return };
        let held = keys::modifier_held();
        if held && finished.since.elapsed() < KEYS_UP_WITHIN {
            return;
        }
        let Some(Finished { done, .. }) = self.finished.take() else { return };
        self.end();
        let typed = std::mem::take(&mut self.typed);
        let before_caret = if typed.stopped { "" } else { &done.before_caret };
        let text = done.text.unwrap_or_default();
        match self.session.transcript(done.id, &text, system::foreground_window(), before_caret) {
            Outcome::Paste(text) if typed.text.is_empty() => self.paste(&text, held),
            Outcome::Paste(text) => self.finish_typing(&typed.text, &text, &done.before_caret_now, held),
            Outcome::Keep => self.tray.notify("You moved on before the final text. Use Copy last dictation."),
            Outcome::Nothing => {}
        }
    }

    /// Corrects the live words where the final text differs.
    fn finish_typing(&mut self, typed: &str, text: &str, before_caret: &str, held: bool) {
        let edit = Edit::between(typed, text);
        // Some apps never tell what is before the caret. Then trust that the typed words are still there.
        let safe = before_caret.is_empty() || still_there(before_caret, typed, edit.erase);
        if held || !safe || !keys::type_edit(&edit) {
            self.session.input(); // what is in the field is not what the next dictation would join
            self.tray.notify("The last words could not be corrected. Use Copy last dictation for the final text.");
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
        if self.listening.as_ref().is_some_and(|l| l.meter.failed()) {
            self.microphone_failed();
        }
        let level = self.listening.as_ref().map_or(0.0, |l| capsule::level(l.meter.loudness()));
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
        self.listening = None;
        self.session.cancel();
        self.end();
        self.cue(Cue::Error);
        self.tray.notify("The microphone is not available. Check Settings > Privacy & security > Microphone.");
    }

    fn cue(&self, cue: Cue) {
        if self.settings.sounds {
            system::play(cue);
        }
    }

    /// Switches now, or once the language is downloaded.
    fn choose_language(&mut self, language: Language) {
        if files::model(&language.pack.file()).exists() {
            self.downloads.want_nothing();
            self.settings.language = language.code.into();
            let _ = self.orders.send(Order::Use(language));
            return;
        }
        if !self.ready {
            self.use_included(); // meanwhile
        }
        if self.downloads.want(language) {
            self.tray.notify(&format!("Downloading {} ({}).", language.name, megabytes(language)));
        }
    }

    fn use_included(&mut self) {
        self.settings.language = languages::DEFAULT.into();
        if let Some(language) = languages::find(languages::DEFAULT) {
            let _ = self.orders.send(Order::Use(language));
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.settings.save(&files::settings()) {
            files::log(&format!("settings not saved: {e}"));
        }
    }

    fn menu(&mut self) -> ControlFlow<()> {
        let s = &self.settings;
        let all = languages::all();
        let current = all.iter().find(|l| l.code == s.language).map_or("", |l| l.name);
        let language = match self.downloads.progress() {
            Some((name, percent)) => format!("Language: {current} (downloading {name}, {percent}%)"),
            None => format!("Language: {current}"),
        };
        let choices = all.iter().map(|l| {
            let here = files::model(&l.pack.file()).exists();
            let label = if here { l.name.into() } else { format!("{}\t{}", l.name, megabytes(*l)) };
            Item::choice(label, l.code == s.language, Choice::Language(*l))
        });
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
            Item::Columns { label: language, items: choices.collect() },
            Item::Submenu { label: "Microphone".into(), items: microphones },
            Item::Submenu { label: "Hold to talk".into(), items: shortcuts.into() },
            Item::action("Vocabulary…", Choice::Vocabulary),
            Item::Separator,
            Item::choice("Show words while speaking", s.live_words, Choice::LiveWords),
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
            Choice::Language(language) => self.choose_language(language),
            Choice::Microphone(id) => self.settings.microphone = id,
            Choice::LiveWords => self.settings.live_words = !self.settings.live_words,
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

fn megabytes(language: Language) -> String {
    format!("{} MB", language.pack.size.div_ceil(1_000_000))
}
