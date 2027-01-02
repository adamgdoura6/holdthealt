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
    shortcut::{BETWEEN_TAPS_MS, KeyEvent, Shortcut},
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
        settings::{self as settings_window, Change, Form, List, Status},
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
const CHOOSE_LANGUAGE: usize = 5;
const PROGRESS: usize = 6;
const HIDE_NAME: usize = 7;

/// Long enough for a slow app to read the clipboard after Ctrl+V.
const RESTORE_AFTER_MS: u32 = 700;
/// After this pause, the next dictation starts afresh.
const JOIN_WITHIN_MS: u32 = 60_000;
/// Live corrections longer than this are left to the final text.
const MOST_ERASED_LIVE: usize = 40;
/// Arrow keys pass through many languages on the way to one, and each could start a download.
const CHOOSE_LANGUAGE_AFTER_MS: u32 = 700;
/// How long the name of a language stays on screen after switching to it.
const NAME_MS: u32 = 1200;
/// How long to wait for the shortcut's own keys to be let go before pasting.
const KEYS_UP_WITHIN: Duration = Duration::from_secs(2);
/// A double tap opens and closes the menu of the app in front. Its text field needs a moment to get the caret back.
const MENU_CLOSES_WITHIN: Duration = Duration::from_millis(100);
/// Someone may tap twice to stop, too. The second tap must not start again.
const STOPPED_JUST_NOW: Duration = Duration::from_millis(BETWEEN_TAPS_MS as u64 + 200);

#[derive(Clone)]
enum Choice {
    Settings,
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
    /// Started by a double tap: goes on until the shortcut is pressed again.
    hands_free: bool,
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
    /// When the shortcut last ended a hands-free dictation.
    stopped: Option<Instant>,
    finished: Option<Finished>,
    typed: Typed,
    borrowed: Option<Borrowed>,
    /// Picked in the settings window a moment ago.
    picked: Option<Language>,
    /// The microphones as listed in the settings window; `None` is the Windows default.
    microphones: Vec<Option<String>>,
}

/// Opens the settings too, unless started in the background.
pub fn run(background: bool) -> Result<(), String> {
    let text = |e: holdthealt_windows::Error| e.to_string();
    let window = Window::new().map_err(text)?;
    let tray = Tray::new(window.0).map_err(text)?;
    let mut settings = Settings::load(&files::settings());
    let chosen = std::mem::replace(&mut settings.language, languages::DEFAULT.into());
    let (outbox, replies) = Outbox::new(window.waker());
    keyboard::set_shortcut(settings.shortcut);
    keyboard::set_languages(settings.languages.len());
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
        stopped: None,
        finished: None,
        typed: Typed::default(),
        borrowed: None,
        picked: None,
        microphones: Vec::new(),
    };
    if let Err(e) = window.watch_settings_shortcut() {
        files::log(&format!("Ctrl+Alt+H is taken: {e}"));
    }
    if let Err(e) = system::renew_start_with_windows() {
        files::log(&format!("start with Windows: {e}"));
    }
    let chosen = [&chosen, languages::DEFAULT].into_iter().find_map(languages::find);
    if let Some(language) = chosen {
        app.choose_language(language);
    }
    if !background {
        app.open_settings();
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
            Event::Key(KeyEvent::DoubleTap, _) => self.double_tap(),
            Event::Key(KeyEvent::Cancel, replay) => self.cancel(replay),
            Event::Key(KeyEvent::Input, _) => self.session.input(),
            Event::Key(KeyEvent::Language, _) => {}
            Event::Language(slot) => self.language_key(slot),
            Event::Click => self.click(),
            Event::Timer(FRAME) => self.frame(),
            Event::Timer(HELD) => {
                if self.stop_holding() {
                    keyboard::take_keys();
                    self.listen(Duration::ZERO);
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
            Event::OpenSettings => self.open_settings(),
            Event::Changed(change) => self.changed(change),
            Event::NoWebView(reason) => self.open_plain_settings(&reason),
            Event::Timer(CHOOSE_LANGUAGE) => {
                self.window.stop_timer(CHOOSE_LANGUAGE);
                if let Some(language) = self.picked.take() {
                    self.pick_language(language, false);
                }
            }
            Event::Timer(HIDE_NAME) => {
                self.window.stop_timer(HIDE_NAME);
                if self.listening.is_none() {
                    self.say("");
                }
            }
            Event::Timer(PROGRESS) => {
                settings_window::set_status(&self.status());
                if self.downloads.progress().is_none() || !settings_window::is_open() {
                    self.window.stop_timer(PROGRESS);
                }
            }
            Event::Quit => return ControlFlow::Break(()),
            Event::Timer(_) | Event::Wake => {}
        }
        ControlFlow::Continue(())
    }

    fn reply(&mut self, reply: Reply) {
        let settled = matches!(reply, Reply::Ready | Reply::Unusable(_) | Reply::Downloaded { .. });
        self.take(reply);
        if settled {
            self.refresh_settings();
        }
    }

    fn take(&mut self, reply: Reply) {
        match reply {
            Reply::Ready => {
                self.ready = true;
                if !files::settings().exists() {
                    self.save_settings();
                    let shortcut = self.settings.shortcut.label();
                    self.tray.notify(&format!(
                        "Ready. Hold {shortcut}, speak, then let go. Or tap it twice to talk hands-free."
                    ));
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
        if self.listening.as_ref().is_some_and(|l| l.hands_free) {
            // Or this tap would open a menu, and the text would go there.
            keyboard::take_keys();
            self.stopped = Some(Instant::now());
            return self.finish();
        }
        if self.stopped_just_now() {
            return keyboard::take_keys();
        }
        let hold = self.settings.shortcut.hold();
        if hold.is_zero() {
            keyboard::take_keys();
            return self.listen(Duration::ZERO);
        }
        self.holding = true;
        self.window.start_timer(HELD, hold.as_millis() as u32);
    }

    fn stopped_just_now(&self) -> bool {
        self.stopped.is_some_and(|s| s.elapsed() < STOPPED_JUST_NOW)
    }

    /// Keeps listening with nothing held.
    fn double_tap(&mut self) {
        if self.stop_holding() {
            // Other apps saw both taps.
            self.session.input();
            self.listen(MENU_CLOSES_WITHIN);
        }
        // Shortcuts that need no holding were already listening.
        if let Some(listening) = &mut self.listening {
            listening.hands_free = true;
        }
    }

    /// Whether the shortcut was still waiting to be held long enough.
    fn stop_holding(&mut self) -> bool {
        self.window.stop_timer(HELD);
        std::mem::take(&mut self.holding)
    }

    /// Looks for the caret after `settle`.
    fn listen(&mut self, settle: Duration) {
        if !self.ready {
            return self.tray.notify("Still starting. Try again in a moment.");
        }
        if !self.session.press(system::foreground_window()) {
            return;
        }
        self.typed = Typed::default();
        let (send, field) = mpsc::channel();
        thread::spawn(move || {
            thread::sleep(settle);
            send.send(caret::read())
        });
        let recording = Recording::start(self.settings.microphone.clone());
        let (done, wait) = mpsc::channel();
        self.listening = Some(Listening { meter: recording.meter(), done, since: Instant::now(), hands_free: false });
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
        self.window.stop_timer(HIDE_NAME);
        self.say("");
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
        self.finish();
    }

    /// Stops listening and asks for the final text.
    fn finish(&mut self) {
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

    /// Alt and a number. Alt has already ended a hands-free dictation, whose text still arrives in its own language.
    fn language_key(&mut self, slot: usize) {
        keyboard::keep_menu_closed();
        self.stop_holding();
        if self.listening.is_some() {
            self.cancel(None);
        }
        let Some(language) = self.switch_language(slot) else { return };
        if !self.capsule.visible()
            && let Err(e) = self.indicator.place()
        {
            files::log(&format!("indicator: {e}"));
        }
        let here = files::model(&language.pack.file()).exists();
        self.say(&if here { language.name.into() } else { format!("Downloading {}", language.name) });
        self.window.start_timer(HIDE_NAME, NAME_MS);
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
        settings_window::set_listening(mode == Mode::Listening);
        self.window.start_timer(FRAME, 15);
    }

    fn frame(&mut self) {
        if self.listening.as_ref().is_some_and(|l| l.meter.failed()) {
            self.microphone_failed();
        }
        if self.listening.as_ref().is_some_and(|l| l.since.elapsed() >= microphone::LONGEST) {
            self.finish();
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

    /// The one in use, or on its way.
    fn current_language(&self) -> &str {
        self.downloads.wanted().map_or(&self.settings.language, |l| l.code)
    }

    /// The user chose this one from the whole list.
    fn pick_language(&mut self, language: Language, add: bool) {
        let current = self.current_language().to_string();
        self.settings.prefer(language.code, &current, add);
        keyboard::set_languages(self.settings.languages.len());
        self.use_language(language);
    }

    /// Switches to one of the preferred languages.
    fn switch_language(&mut self, slot: usize) -> Option<Language> {
        let language = languages::find(self.settings.languages.get(slot)?)?;
        if language.code != self.current_language() {
            self.use_language(language);
        }
        Some(language)
    }

    fn use_language(&mut self, language: Language) {
        self.window.stop_timer(CHOOSE_LANGUAGE);
        self.picked = None;
        self.choose_language(language);
        self.save_settings();
        self.refresh_settings();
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

    fn open_settings(&mut self) {
        let form = self.form();
        match settings_window::open(&form, &files::web_view()) {
            Ok(()) => self.window.start_timer(PROGRESS, 500),
            Err(e) => self.open_plain_settings(&e.to_string()),
        }
    }

    fn open_plain_settings(&mut self, reason: &str) {
        files::log(&format!("no WebView2: {reason}"));
        settings_window::use_plain();
        let form = self.form();
        if let Err(e) = settings_window::open(&form, &files::web_view()) {
            files::log(&format!("settings window: {e}"));
        }
        self.window.start_timer(PROGRESS, 500);
    }

    /// Something shown in the settings window may have changed.
    fn refresh_settings(&mut self) {
        // While the user is picking a language, the list must not jump back.
        if settings_window::is_open() && self.picked.is_none() {
            let form = self.form();
            settings_window::show(&form);
            self.window.start_timer(PROGRESS, 500);
        }
    }

    fn form(&mut self) -> Form {
        let all = languages::all();
        let s = &self.settings;
        let language = self.current_language().to_string();
        let place = |code: &str| all.iter().position(|l| l.code == code);
        let preferred = s.languages.iter().filter_map(|code| place(code)).collect();
        let size = |l: &Language| (!files::model(&l.pack.file()).exists()).then(|| megabytes(*l));
        let devices = microphone::devices().unwrap_or_default();
        self.microphones = [None].into_iter().chain(devices.iter().map(|d| Some(d.id.clone()))).collect();
        Form {
            status: self.status(),
            language: List { labels: all.iter().map(|l| l.name.into()).collect(), chosen: place(&language) },
            preferred,
            codes: all.iter().map(|l| l.code).collect(),
            downloads: all.iter().map(size).collect(),
            microphone: List {
                labels: ["Windows default".into()].into_iter().chain(devices.into_iter().map(|d| d.name)).collect(),
                chosen: self.microphones.iter().position(|id| *id == s.microphone),
            },
            shortcut: List {
                labels: Shortcut::ALL.iter().map(|k| k.label().into()).collect(),
                chosen: Shortcut::ALL.iter().position(|&k| k == s.shortcut),
            },
            live_words: s.live_words,
            sounds: s.sounds,
            start_with_windows: system::starts_with_windows(),
        }
    }

    fn status(&self) -> Status {
        let progress = self.downloads.progress();
        let text = match progress {
            Some((name, percent)) => format!("Downloading {name}, {percent}%"),
            None if !self.ready => "Starting".into(),
            None => format!("Hold {}, or tap it twice, and speak.", self.settings.shortcut.label()),
        };
        Status { text, percent: progress.map(|(_, percent)| percent), idle: self.ready && progress.is_none() }
    }

    fn changed(&mut self, change: Change) {
        let choice = match change {
            Change::Language(i) => {
                self.picked = languages::all().get(i).copied();
                return self.window.start_timer(CHOOSE_LANGUAGE, CHOOSE_LANGUAGE_AFTER_MS);
            }
            Change::AddLanguage(i) => {
                if let Some(&language) = languages::all().get(i) {
                    self.pick_language(language, true);
                }
                return;
            }
            Change::SwitchLanguage(i) => {
                self.switch_language(i);
                return;
            }
            Change::Microphone(i) => self.microphones.get(i).cloned().map(Choice::Microphone),
            Change::Shortcut(i) => Shortcut::ALL.get(i).copied().map(Choice::Shortcut),
            Change::LiveWords(on) => (on != self.settings.live_words).then_some(Choice::LiveWords),
            Change::Sounds(on) => (on != self.settings.sounds).then_some(Choice::Sounds),
            Change::StartWithWindows(on) => (on != system::starts_with_windows()).then_some(Choice::StartWithWindows),
            Change::Vocabulary => Some(Choice::Vocabulary),
        };
        if let Some(choice) = choice {
            let _ = self.choose(choice); // only Quit ends the app
            settings_window::set_status(&self.status());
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
            Item::action("Settings…\tCtrl+Alt+H", Choice::Settings),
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
            Ok(Some(choice)) => {
                let flow = self.choose(choice);
                self.refresh_settings();
                return flow;
            }
            Ok(None) => {}
            Err(e) => files::log(&format!("menu: {e}")),
        }
        ControlFlow::Continue(())
    }

    fn choose(&mut self, choice: Choice) -> ControlFlow<()> {
        match choice {
            Choice::Quit => return ControlFlow::Break(()),
            Choice::Settings => self.open_settings(),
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
            Choice::Language(language) => self.pick_language(language, false),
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
