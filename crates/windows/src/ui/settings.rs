//! The settings window: ordinary Windows controls, one per row. It only shows a [`Form`] and reports what was changed.
use std::cell::{Cell, RefCell};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
        UI::{Controls::CB_SETMINVISIBLE, HiDpi::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, Result, w},
};

use super::window::{Event, queue};

/// What the user changed. Numbers are places in the lists of the [`Form`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Language(usize),
    Microphone(usize),
    Shortcut(usize),
    LiveWords(bool),
    Sounds(bool),
    StartWithWindows(bool),
    Vocabulary,
}

/// The choices of one list, and which one is chosen.
#[derive(Default)]
pub struct List {
    pub labels: Vec<String>,
    pub chosen: Option<usize>,
}

#[derive(Default)]
pub struct Form {
    /// One line at the top, such as how far a download is.
    pub status: String,
    pub language: List,
    pub microphone: List,
    pub shortcut: List,
    pub live_words: bool,
    pub sounds: bool,
    pub start_with_windows: bool,
}

const STATUS: i32 = 100;
const LANGUAGE: i32 = 101;
const MICROPHONE: i32 = 102;
const SHORTCUT: i32 = 103;
const LIVE_WORDS: i32 = 104;
const SOUNDS: i32 = 105;
const START: i32 = 106;
const VOCABULARY: i32 = 107;
const CLOSE: i32 = 2; // IDCANCEL, which is also what Esc sends
const LABEL: i32 = 200;

/// Sizes at 100% scale.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 412;

/// Kind, text, id, extra style, and x, y, width, height at 100% scale. Tab moves in this order.
type Control = (PCWSTR, PCWSTR, i32, i32, [i32; 4]);
const TEXT: PCWSTR = w!("STATIC");
const LIST: PCWSTR = w!("COMBOBOX");
const BUTTON: PCWSTR = w!("BUTTON");
const DROP: i32 = CBS_DROPDOWNLIST | WS_VSCROLL.0 as i32 | WS_TABSTOP.0 as i32;
const TICK: i32 = BS_AUTOCHECKBOX | WS_TABSTOP.0 as i32;
const PUSH: i32 = BS_PUSHBUTTON | WS_TABSTOP.0 as i32;
#[rustfmt::skip]
const CONTROLS: [Control; 13] = [
    (TEXT, w!(""), STATUS, 0, [24, 22, 432, 24]),
    (TEXT, w!("&Language"), LABEL, 0, [24, 66, 130, 24]),
    (LIST, w!(""), LANGUAGE, DROP, [160, 62, 296, 400]),
    (TEXT, w!("&Microphone"), LABEL, 0, [24, 108, 130, 24]),
    (LIST, w!(""), MICROPHONE, DROP, [160, 104, 296, 300]),
    (TEXT, w!("&Hold to talk"), LABEL, 0, [24, 150, 130, 24]),
    (LIST, w!(""), SHORTCUT, DROP, [160, 146, 296, 200]),
    (BUTTON, w!("Show &words while speaking"), LIVE_WORDS, TICK, [24, 194, 432, 28]),
    (BUTTON, w!("&Sounds"), SOUNDS, TICK, [24, 226, 432, 28]),
    (BUTTON, w!("Start with &Windows"), START, TICK, [24, 258, 432, 28]),
    (TEXT, w!("When this window is closed, HoldTheAlt keeps running beside the clock. Ctrl + Alt + H opens it again."), LABEL, 0, [24, 300, 432, 44]),
    (BUTTON, w!("&Edit word list…"), VOCABULARY, PUSH, [24, 358, 150, 32]),
    (BUTTON, w!("Close"), CLOSE, PUSH, [356, 358, 100, 32]),
];

/// Letters typed within this time of each other are one word.
const TYPING_MS: u64 = 1200;

thread_local! {
    /// What was typed into a list, and when.
    static TYPED: RefCell<(String, u64)> = const { RefCell::new((String::new(), 0)) };
    static OPEN: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static FONT: Cell<HFONT> = const { Cell::new(HFONT(std::ptr::null_mut())) };
}

/// Lets Tab, Esc and the underlined letters work. True if `message` was one of those.
pub(super) fn handled(message: &MSG) -> bool {
    let window = OPEN.get();
    !window.is_invalid() && (typed(message) || unsafe { IsDialogMessageW(window, message) }.as_bool())
}

/// Finds the choice that starts with what was typed. By itself, a Windows list only looks at one letter.
fn typed(message: &MSG) -> bool {
    let id = unsafe { GetDlgCtrlID(message.hwnd) };
    let Some(letter) = char::from_u32(message.wParam.0 as u32).filter(|c| !c.is_control()) else { return false };
    if message.message != WM_CHAR || ![LANGUAGE, MICROPHONE, SHORTCUT].contains(&id) {
        return false;
    }
    let word = TYPED.with_borrow_mut(|(word, at)| {
        let now = unsafe { GetTickCount64() };
        if now - *at > TYPING_MS {
            word.clear();
        }
        *at = now;
        word.push(letter);
        HSTRING::from(word.as_str())
    });
    let found = send(id, CB_FINDSTRING, usize::MAX, word.as_ptr() as isize);
    if found >= 0 && found != send(id, CB_GETCURSEL, 0, 0) {
        send(id, CB_SETCURSEL, found as usize, 0);
        // In an open list, Enter or a click decides.
        if send(id, CB_GETDROPPEDSTATE, 0, 0) == 0
            && let Some(change) = changed(id, CBN_SELENDOK)
        {
            queue(Event::Changed(change));
        }
    }
    true
}

pub fn is_open() -> bool {
    !OPEN.get().is_invalid()
}

/// Opens the window, or brings it to the front.
pub fn open(form: &Form) -> Result<()> {
    unsafe {
        if !is_open() {
            create()?;
        }
        show(form);
        let window = OPEN.get();
        let _ = ShowWindow(window, if IsIconic(window).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(GetDlgItem(Some(window), LANGUAGE).ok());
    }
    Ok(())
}

/// Shows new values in the open window.
pub fn show(form: &Form) {
    set_status(&form.status);
    for (id, list) in [(LANGUAGE, &form.language), (MICROPHONE, &form.microphone), (SHORTCUT, &form.shortcut)] {
        // An open list is being used right now.
        if send(id, CB_GETDROPPEDSTATE, 0, 0) != 0 {
            continue;
        }
        send(id, WM_SETREDRAW, 0, 0);
        send(id, CB_RESETCONTENT, 0, 0);
        for label in &list.labels {
            let label = HSTRING::from(label);
            send(id, CB_ADDSTRING, 0, label.as_ptr() as isize);
        }
        send(id, CB_SETCURSEL, list.chosen.unwrap_or(usize::MAX), 0);
        send(id, WM_SETREDRAW, 1, 0);
        if let Ok(control) = unsafe { GetDlgItem(Some(OPEN.get()), id) } {
            let _ = unsafe { InvalidateRect(Some(control), None, true) };
        }
    }
    for (id, on) in [(LIVE_WORDS, form.live_words), (SOUNDS, form.sounds), (START, form.start_with_windows)] {
        send(id, BM_SETCHECK, on as usize, 0);
    }
}

pub fn set_status(text: &str) {
    unsafe {
        let mut now = [0; 256];
        let length = GetDlgItemTextW(OPEN.get(), STATUS, &mut now) as usize;
        // Setting the same text again would flicker.
        if String::from_utf16_lossy(&now[..length]) != text {
            let _ = SetDlgItemTextW(OPEN.get(), STATUS, &HSTRING::from(text));
        }
    }
}

fn send(id: i32, message: u32, wparam: usize, lparam: isize) -> isize {
    unsafe { SendDlgItemMessageW(OPEN.get(), id, message, WPARAM(wparam), LPARAM(lparam)) }.0
}

unsafe fn create() -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszClassName: w!("HoldTheAltSettings"),
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly the second time
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let area = screen.rcWork;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let window = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.lpszClassName,
            w!("HoldTheAlt"),
            style,
            area.left,
            area.top,
            WIDTH,
            HEIGHT,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        OPEN.set(window);
        for (kind, text, id, extra, _) in CONTROLS {
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(extra as u32);
            let id = Some(HMENU(id as _));
            CreateWindowExW(Default::default(), kind, text, style, 0, 0, 0, 0, Some(window), id, None, None)?;
        }
        let dpi = GetDpiForWindow(window);
        let mut outer = RECT { right: scaled(WIDTH, dpi), bottom: scaled(HEIGHT, dpi), ..Default::default() };
        AdjustWindowRectExForDpi(&mut outer, style, false, WS_EX_CONTROLPARENT, dpi)?;
        let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
        let x = area.left + (area.right - area.left - width) / 2;
        let y = area.top + (area.bottom - area.top - height) / 2;
        SetWindowPos(window, None, x, y.max(area.top), width, height, SWP_NOZORDER | SWP_NOACTIVATE)?;
        arrange(window, dpi);
        Ok(())
    }
}

fn scaled(size: i32, dpi: u32) -> i32 {
    size * dpi as i32 / 96
}

/// Places the controls and sets their font for this screen's scale.
unsafe fn arrange(window: HWND, dpi: u32) {
    unsafe {
        let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some(&mut metrics as *mut _ as _),
            0,
            dpi,
        );
        metrics.lfMessageFont.lfHeight = -scaled(15, dpi);
        let font = CreateFontIndirectW(&metrics.lfMessageFont);
        let mut child = GetWindow(window, GW_CHILD);
        for (.., [x, y, width, height]) in CONTROLS {
            let Ok(control) = child else { break };
            SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            let [x, y, width, height] = [x, y, width, height].map(|v| scaled(v, dpi));
            let _ = MoveWindow(control, x, y, width, height, true);
            child = GetWindow(control, GW_HWNDNEXT);
        }
        for id in [LANGUAGE, MICROPHONE, SHORTCUT] {
            send(id, CB_SETMINVISIBLE, 14, 0);
            send(id, CB_SETDROPPEDWIDTH, scaled(350, dpi) as usize, 0);
        }
        let _ = DeleteObject(FONT.replace(font).into());
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_COMMAND => {
                let (id, notice) = ((wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32);
                if id == CLOSE {
                    let _ = DestroyWindow(window);
                } else if let Some(change) = changed(id, notice) {
                    queue(Event::Changed(change));
                }
            }
            WM_CTLCOLORSTATIC => {
                let dc = HDC(wparam.0 as _);
                SetBkColor(dc, COLORREF(GetSysColor(COLOR_WINDOW)));
                SetTextColor(dc, COLORREF(GetSysColor(COLOR_WINDOWTEXT)));
                return LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize);
            }
            WM_DPICHANGED => {
                // SAFETY: Windows passes the size it suggests.
                let to = &*(lparam.0 as *const RECT);
                let (width, height) = (to.right - to.left, to.bottom - to.top);
                let _ = SetWindowPos(window, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                arrange(window, (wparam.0 & 0xFFFF) as u32);
            }
            WM_DESTROY => {
                OPEN.set(HWND::default());
                let _ = DeleteObject(FONT.take().into());
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

fn changed(id: i32, notice: u32) -> Option<Change> {
    let chosen = || usize::try_from(send(id, CB_GETCURSEL, 0, 0)).ok();
    let ticked = || send(id, BM_GETCHECK, 0, 0) == 1;
    match (id, notice) {
        // Not CBN_SELCHANGE, which also comes while the user is still looking through the open list.
        (LANGUAGE, CBN_SELENDOK) => chosen().map(Change::Language),
        (MICROPHONE, CBN_SELENDOK) => chosen().map(Change::Microphone),
        (SHORTCUT, CBN_SELENDOK) => chosen().map(Change::Shortcut),
        (LIVE_WORDS, BN_CLICKED) => Some(Change::LiveWords(ticked())),
        (SOUNDS, BN_CLICKED) => Some(Change::Sounds(ticked())),
        (START, BN_CLICKED) => Some(Change::StartWithWindows(ticked())),
        (VOCABULARY, BN_CLICKED) => Some(Change::Vocabulary),
        _ => None,
    }
}
