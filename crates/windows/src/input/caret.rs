//! Looks at the place the text will go, through UI Automation: whether anything can be typed there, and the text
//! before the caret, so names already on screen are spelled the same way.
//! Many apps offer little of it. What is read never leaves the computer and is never logged.
use holdthealt_core::engine::Context;
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::Result,
};

const LONGEST: i32 = 500;
/// An app that is busy must not hold up the dictation.
const TIMEOUT_MS: u32 = 300;
/// Terminals take typing but do not say so. Windows Terminal, the old console, and Git Bash.
const TERMINALS: [&str; 3] = ["CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass", "mintty"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Text can be typed at the caret.
    Writable,
    /// A password: nothing may be read or shown.
    Secret,
    /// Nowhere to type, as far as Windows can tell.
    #[default]
    Nowhere,
}

/// Slow with some apps: call it from a thread that may wait.
pub fn read() -> (Place, Context) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let field = focused_field();
    if let Ok(field) = &field
        && unsafe { field.CurrentIsPassword() }.is_ok_and(|secret| secret.as_bool())
    {
        return (Place::Secret, Context::default());
    }
    let window = unsafe { GetForegroundWindow() };
    let writable = field.as_ref().is_ok_and(|f| takes_typing(f).unwrap_or(false))
        || has_caret()
        || TERMINALS.contains(&text(|buffer| unsafe { GetClassNameW(window, buffer) }).as_str());
    let before_caret = field.and_then(|f| before_caret(&f)).unwrap_or_default();
    let title = text(|buffer| unsafe { GetWindowTextW(window, buffer) });
    (if writable { Place::Writable } else { Place::Nowhere }, Context { title, before_caret })
}

fn focused_field() -> Result<IUIAutomationElement> {
    unsafe {
        let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        automation.SetConnectionTimeout(TIMEOUT_MS)?;
        automation.SetTransactionTimeout(TIMEOUT_MS)?;
        automation.GetFocusedElement()
    }
}

/// Web pages are read-only documents, while word processors are writable ones.
fn takes_typing(field: &IUIAutomationElement) -> Result<bool> {
    unsafe {
        let kind = field.CurrentControlType()?;
        let value: Result<IUIAutomationValuePattern> = field.GetCurrentPatternAs(UIA_ValuePatternId);
        let read_only = value.and_then(|v| v.CurrentIsReadOnly()).map(|r| r.as_bool());
        Ok(match read_only {
            Ok(read_only) => {
                !read_only
                    && [UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind)
            }
            Err(_) => kind == UIA_EditControlTypeId,
        })
    }
}

/// Older apps use Windows' own blinking caret.
fn has_caret() -> bool {
    unsafe {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndCaret.is_invalid()
    }
}

fn before_caret(field: &IUIAutomationElement) -> Result<String> {
    unsafe {
        let pattern: IUIAutomationTextPattern = field.GetCurrentPatternAs(UIA_TextPatternId)?;
        let selection = pattern.GetSelection()?.GetElement(0)?;
        let before = selection.Clone()?;
        before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &selection, TextPatternRangeEndpoint_Start)?;
        before.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -LONGEST)?;
        Ok(String::from_utf16_lossy(&before.GetText(LONGEST)?))
    }
}

fn text(read: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut buffer = [0u16; 256];
    let length = read(&mut buffer);
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}
