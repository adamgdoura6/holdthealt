//! The settings as a page in WebView2. The page gets JSON messages and answers with a [`Change`] in JSON.
use std::{cell::RefCell, path::Path, sync::LazyLock};

use serde_json::{Value, json};
use webview_windows::{Win32::Foundation as web_foundation, core::Interface};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{Dwm::*, Gdi::CreateSolidBrush},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HRESULT, Result, w},
};

use super::{Change, Form, Status, frame};
use crate::ui::window::{Event, queue};

/// The page, with the website's language menu in it.
static PAGE: LazyLock<String> = LazyLock::new(|| {
    include_str!("page.html").replace("/* language menu */", include_str!("../../../../../site/languages.js"))
});
const WIDTH: i32 = 820;
const HEIGHT: i32 = 500;
/// Blue, green, red.
const YELLOW: COLORREF = COLORREF(0x3BD4FF);
const BLACK: COLORREF = COLORREF(0x111111);
/// If the page has not answered by then, WebView2 is broken here.
const PATIENCE_MS: u32 = 10_000;

struct Open {
    window: HWND,
    form: Form,
    listening: bool,
    controller: Option<ICoreWebView2Controller>,
    page: Option<ICoreWebView2>,
    /// The page is there and listens.
    ready: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    OPEN.with_borrow(Option::is_some)
}

pub fn open(form: &Form, folder: &Path) -> Result<()> {
    if let Some(window) = OPEN.with_borrow(|o| o.as_ref().map(|o| o.window)) {
        show(form);
        frame::bring_to_front(window);
        return Ok(());
    }
    let background = unsafe { CreateSolidBrush(YELLOW) };
    let window = frame::window(w!("HoldTheAltPage"), Some(procedure), background, WIDTH, HEIGHT)?;
    let form = form.clone();
    OPEN.set(Some(Open { window, form, listening: false, controller: None, page: None, ready: false }));
    for (what, color) in [(DWMWA_CAPTION_COLOR, YELLOW), (DWMWA_TEXT_COLOR, BLACK)] {
        // Windows 10 keeps its own colours.
        let _ = unsafe { DwmSetWindowAttribute(window, what, &color as *const _ as _, size_of::<COLORREF>() as u32) };
    }
    if let Err(e) = start(window, folder) {
        close();
        return Err(Error::new(HRESULT(e.code().0), e.message()));
    }
    unsafe { SetTimer(Some(window), 1, PATIENCE_MS, None) };
    frame::bring_to_front(window);
    Ok(())
}

pub fn close() {
    if let Some(window) = OPEN.with_borrow(|o| o.as_ref().map(|o| o.window)) {
        let _ = unsafe { DestroyWindow(window) };
    }
}

pub fn show(form: &Form) {
    OPEN.with_borrow_mut(|o| {
        if let Some(o) = o {
            o.form = form.clone();
        }
    });
    send(&json!({ "form": form }));
}

pub fn set_status(status: &Status) {
    let changed = OPEN.with_borrow_mut(|o| match o {
        Some(o) if o.form.status != *status => {
            o.form.status = status.clone();
            true
        }
        _ => false,
    });
    if changed {
        send(&json!({ "status": status }));
    }
}

pub fn set_listening(on: bool) {
    let changed = OPEN.with_borrow_mut(|o| o.as_mut().is_some_and(|o| std::mem::replace(&mut o.listening, on) != on));
    if changed {
        send(&json!({ "listening": on }));
    }
}

/// Before the page is ready this does nothing: it gets the whole form then.
fn send(message: &Value) {
    let page = OPEN.with_borrow(|o| o.as_ref().filter(|o| o.ready).and_then(|o| o.page.clone()));
    if let Some(page) = page {
        let _ = unsafe { page.PostWebMessageAsJson(&webview_windows::core::HSTRING::from(message.to_string())) };
    }
}

type WebResult<T> = webview_windows::core::Result<T>;

/// Starts WebView2, which answers through the message loop.
fn start(window: HWND, folder: &Path) -> WebResult<()> {
    let options = CoreWebView2EnvironmentOptions::default();
    // The page is part of the app, so there is nothing to look up or to report.
    let quiet = "--disable-background-networking --disable-component-update --disable-domain-reliability \
                 --disable-features=msSmartScreenProtection,OptimizationHints";
    unsafe { options.set_additional_browser_arguments(quiet.into()) };
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment| {
        let made = result.and_then(|()| {
            let environment = environment.ok_or_else(missing)?;
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
                if let Err(e) = result.and_then(|()| fill(window, controller.ok_or_else(missing)?)) {
                    failed(window, &e.to_string());
                }
                Ok(())
            }));
            unsafe { environment.CreateCoreWebView2Controller(web_foundation::HWND(window.0), &handler) }
        });
        if let Err(e) = made {
            failed(window, &e.to_string());
        }
        Ok(())
    }));
    let folder = webview_windows::core::HSTRING::from(folder);
    let options: ICoreWebView2EnvironmentOptions = options.into();
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(webview_windows::core::PCWSTR::null(), &folder, &options, &handler)
    }
}

fn missing() -> webview_windows::core::Error {
    webview_windows::core::Error::from_hresult(web_foundation::E_POINTER)
}

fn failed(window: HWND, error: &str) {
    if OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.window == window)) {
        queue(Event::NoWebView(error.into()));
    }
}

fn fill(window: HWND, controller: ICoreWebView2Controller) -> WebResult<()> {
    unsafe {
        // Closed while WebView2 was starting.
        if !OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.window == window)) {
            return controller.Close();
        }
        controller.SetBounds(inside(window))?;
        if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() {
            controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0xFF, G: 0xD4, B: 0x3B })?;
        }
        let page = controller.CoreWebView2()?;
        let settings = page.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
            settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings8>() {
            settings.SetIsReputationCheckingRequired(false)?;
        }
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, message| {
            let mut json = webview_windows::core::PWSTR::null();
            if let Some(message) = message {
                message.WebMessageAsJson(&mut json)?;
                received(window, &take_pwstr(json));
            }
            Ok(())
        }));
        page.add_WebMessageReceived(&handler, &mut 0)?;
        page.NavigateToString(&webview_windows::core::HSTRING::from(PAGE.as_str()))?;
        OPEN.with_borrow_mut(|o| {
            if let Some(o) = o {
                o.controller = Some(controller);
                o.page = Some(page);
            }
        });
        Ok(())
    }
}

fn received(window: HWND, message: &str) {
    match message {
        "\"ready\"" => {
            let _ = unsafe { KillTimer(Some(window), 1) };
            let now = OPEN.with_borrow_mut(|o| {
                let o = o.as_mut()?;
                o.ready = true;
                Some((json!({ "form": o.form, "listening": o.listening }), o.controller.clone()))
            });
            let Some((form, controller)) = now else { return };
            send(&form);
            if let Some(controller) = controller {
                let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
            }
        }
        // Not at once: this runs inside a call from the page that would go away.
        "\"close\"" => {
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        _ => {
            if let Ok(change) = serde_json::from_str::<Change>(message) {
                queue(Event::Changed(change));
                // The message loop only looks at the queue after a message of its own.
                let _ = unsafe { PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)) };
            }
        }
    }
}

fn inside(window: HWND) -> web_foundation::RECT {
    let mut area = RECT::default();
    let _ = unsafe { GetClientRect(window, &mut area) };
    web_foundation::RECT { left: area.left, top: area.top, right: area.right, bottom: area.bottom }
}

fn controller() -> Option<ICoreWebView2Controller> {
    OPEN.with_borrow(|o| o.as_ref()?.controller.clone())
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_SIZE => {
                if let Some(controller) = controller() {
                    let _ = controller.SetIsVisible(wparam.0 != SIZE_MINIMIZED as usize);
                    let _ = controller.SetBounds(inside(window));
                }
            }
            WM_MOVE => {
                if let Some(controller) = controller() {
                    let _ = controller.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some(controller) = controller() {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_DPICHANGED => {
                frame::moved_to_other_scale(window, wparam.0, lparam.0);
            }
            WM_TIMER => {
                let _ = KillTimer(Some(window), 1);
                failed(window, "the page did not answer");
            }
            WM_DESTROY => {
                // Ends WebView2's processes, and with them the memory they use.
                if let Some(controller) = OPEN.take().and_then(|o| o.controller) {
                    let _ = controller.Close();
                }
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}
