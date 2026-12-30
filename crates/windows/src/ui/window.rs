//! The app's hidden window and message loop.
use std::{cell::RefCell, collections::VecDeque, ops::ControlFlow, sync::OnceLock};

use holdthealt_core::shortcut::KeyEvent;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

use crate::input::{keyboard, keys::Key};

pub(crate) const WM_KEY: u32 = WM_APP + 1;
pub(crate) const WM_TRAY: u32 = WM_APP + 2;
const WM_WAKE: u32 = WM_APP + 3;

#[derive(Debug)]
pub enum Event {
    /// With the key to replay, if a cancelled shortcut was hidden from the app in front.
    Key(KeyEvent, Option<Key>),
    /// A mouse button, only while [`Window::watch_mouse`] is on.
    Click,
    /// The tray icon was clicked.
    Tray,
    /// Explorer restarted and forgot the tray icon.
    TaskbarRestarted,
    Timer(usize),
    /// Another thread called [`Waker::wake`].
    Wake,
    /// Windows is shutting down, or the installer is replacing the app.
    Quit,
}

thread_local! {
    // The window procedure only queues. An open menu runs its own message loop, which would otherwise call the
    // app while it is still busy with the menu.
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

#[derive(Clone, Copy)]
pub struct Window(pub HWND);

/// Wakes the message loop from another thread.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

impl Window {
    /// An ordinary window that is never shown: message-only windows are not told when Explorer restarts.
    pub fn new() -> Result<Window> {
        unsafe {
            TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("HoldTheAlt"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.lpszClassName,
                w!("HoldTheAlt"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(class.hInstance),
                None,
            )
            .map(Window)
        }
    }

    pub fn waker(self) -> Waker {
        Waker(self.0.0 as isize)
    }

    pub fn start_timer(self, id: usize, milliseconds: u32) {
        unsafe { SetTimer(Some(self.0), id, milliseconds, None) };
    }

    pub fn stop_timer(self, id: usize) {
        let _ = unsafe { KillTimer(Some(self.0), id) };
    }

    /// Reports clicks in any app. Off when not needed, since it also delivers every movement.
    pub fn watch_mouse(self, on: bool) {
        let mouse = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if on { self.0 } else { HWND::default() },
        };
        let _ = unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) };
    }

    pub fn run(self, mut handle: impl FnMut(Event) -> ControlFlow<()>) {
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            while let Some(event) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
                if handle(event).is_break() {
                    return;
                }
            }
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let event = match message {
        WM_KEY => keyboard::decode(wparam.0).map(|e| Event::Key(e, Key::unpack(lparam.0))),
        WM_TRAY => matches!(lparam.0 as u32 & 0xFFFF, WM_LBUTTONUP | WM_RBUTTONUP).then_some(Event::Tray),
        WM_WAKE => Some(Event::Wake),
        WM_CLOSE => Some(Event::Quit),
        WM_ENDSESSION if wparam.0 != 0 => Some(Event::Quit),
        WM_TIMER => Some(Event::Timer(wparam.0)),
        WM_INPUT => clicked(HRAWINPUT(lparam.0 as _)).then_some(Event::Click),
        m if Some(&m) == TASKBAR_CREATED.get() => Some(Event::TaskbarRestarted),
        _ => None,
    };
    if let Some(event) = event {
        QUEUE.with_borrow_mut(|q| q.push_back(event));
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn clicked(input: HRAWINPUT) -> bool {
    const ANY_BUTTON_DOWN: u16 = 0x0001 | 0x0004 | 0x0010 | 0x0040 | 0x0100;
    let mut data = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    unsafe {
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let read = GetRawInputData(input, RID_INPUT, Some(&mut data as *mut _ as _), &mut size, header);
        read != u32::MAX
            && data.header.dwType == RIM_TYPEMOUSE.0
            && data.data.mouse.Anonymous.Anonymous.usButtonFlags & ANY_BUTTON_DOWN != 0
    }
}
