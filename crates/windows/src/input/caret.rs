//! Reads the text before the caret through UI Automation, so names already on screen are spelled the same way.
//! Many apps do not offer it. The result never leaves the computer and is never logged.
use undertone_core::engine::Context;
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

/// Slow with some apps: call it from a thread that may wait.
pub fn read() -> Context {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    match before_caret() {
        // Nothing about a password field, not even its window's title.
        Ok(None) => Context::default(),
        Ok(Some(text)) => Context { title: title(), before_caret: text },
        Err(_) => Context { title: title(), before_caret: String::new() },
    }
}

/// `None` in a password field.
fn before_caret() -> Result<Option<String>> {
    unsafe {
        let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        automation.SetConnectionTimeout(TIMEOUT_MS)?;
        automation.SetTransactionTimeout(TIMEOUT_MS)?;
        let field = automation.GetFocusedElement()?;
        if field.CurrentIsPassword()?.as_bool() {
            return Ok(None);
        }
        let pattern: IUIAutomationTextPattern = field.GetCurrentPatternAs(UIA_TextPatternId)?;
        let selection = pattern.GetSelection()?.GetElement(0)?;
        let before = selection.Clone()?;
        before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &selection, TextPatternRangeEndpoint_Start)?;
        before.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -LONGEST)?;
        Ok(Some(String::from_utf16_lossy(&before.GetText(LONGEST)?)))
    }
}

fn title() -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetWindowTextW(GetForegroundWindow(), &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}
