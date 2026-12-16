//! Page dialogs for the WebView2 host: `alert()`, `confirm()`, `prompt()`
//! and `beforeunload`, owned by the main window.

use super::{string, take, Ctx, Pending};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DialogBoxIndirectParamW, EndDialog, GetAncestor, GetDlgItem, GetDlgItemTextW,
    GetWindowLongPtrW, IsWindowVisible, MessageBoxW, SetDlgItemTextW, SetWindowLongPtrW,
    DLGTEMPLATE, GA_ROOT, GWLP_USERDATA, IDOK, MB_OK, MB_OKCANCEL, WM_COMMAND, WM_INITDIALOG,
};

/// The page's origin, which names a dialog's source as browsers do.
fn origin_label(uri: &str) -> String {
    Url::parse(uri)
        .ok()
        .map(|url| url.origin().ascii_serialization())
        .filter(|origin| origin != "null")
        .unwrap_or_default()
}

/// Shows a page dialog for the page Core has in front, while the main window
/// is on screen; any other is answered without accepting, as a closed dialog
/// would be.
pub(super) fn show_dialog(key: u64) {
    let Some(Pending::Dialog {
        args,
        deferral,
        ctx,
    }) = take(key)
    else {
        return;
    };
    let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
    // SAFETY: on the main thread, with the dialog's live arguments and its
    // own deferral.
    let _ = unsafe { args.Kind(&mut kind) };
    let shown = ctx
        .upgrade()
        .filter(|ctx| ctx.host.can_present_ui(ctx.id))
        .and_then(|ctx| Some((owner_window(&ctx)?, ctx)));
    match shown {
        Some((owner, ctx)) => {
            if let Err(error) = run_dialog(&ctx, owner, &args, kind) {
                log::warn!("[school-web] page dialog: {}", error.message());
            }
        }
        // A page off screen may still be left, as Android lets it.
        None if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => {
            let _ = unsafe { args.Accept() };
        }
        None => {}
    }
    let _ = unsafe { deferral.Complete() };
}

/// The main window `ctx`'s dialogs are modal to, while it is on screen: one
/// hidden to the tray shows none, as on macOS.
fn owner_window(ctx: &Ctx) -> Option<HWND> {
    let mut window = HWND::default();
    // SAFETY: on the main thread, with the view's live controller.
    unsafe {
        ctx.controller.ParentWindow(&mut window).ok()?;
        let root = GetAncestor(window, GA_ROOT);
        IsWindowVisible(root).as_bool().then_some(root)
    }
}

fn run_dialog(
    ctx: &Ctx,
    owner: HWND,
    args: &ICoreWebView2ScriptDialogOpeningEventArgs,
    kind: COREWEBVIEW2_SCRIPT_DIALOG_KIND,
) -> windows::core::Result<()> {
    // SAFETY: on the main thread, with the dialog's live arguments; the
    // dialogs are modal to the main window.
    let message = string(|value| unsafe { args.Message(value) })?;
    let title = origin_label(&string(|value| unsafe { args.Uri(value) })?);
    let closed = ctx.host.dialog_opened();
    let answer = match kind {
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => {
            let default = string(|value| unsafe { args.DefaultText(value) })?;
            prompt(owner, &title, &message, &default)
        }
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => {
            unsafe {
                MessageBoxW(
                    Some(owner),
                    &HSTRING::from(message),
                    &HSTRING::from(title),
                    MB_OK,
                )
            };
            Some(String::new())
        }
        _ => {
            // Browsers no longer show a page's own `beforeunload` text.
            let message = match (kind, ctx.host.app()) {
                (COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD, Some(app)) => {
                    crate::native_text::current(&app).leave_page.to_owned()
                }
                _ => message,
            };
            let pressed = unsafe {
                MessageBoxW(
                    Some(owner),
                    &HSTRING::from(message),
                    &HSTRING::from(title),
                    MB_OKCANCEL,
                )
            };
            (pressed == IDOK).then(String::new)
        }
    };
    closed();
    if let Some(text) = answer {
        unsafe {
            if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT {
                args.SetResultText(&HSTRING::from(text))?;
            }
            args.Accept()?;
        }
    }
    Ok(())
}

const PROMPT_EDIT: i32 = 100;

struct PromptState {
    default: String,
    result: Option<String>,
}

/// `prompt()` as a small modal dialog with a text field. Win32 has no input
/// box and no crate in the tree offers one, so the dialog is built from an
/// in-memory template.
fn prompt(owner: HWND, title: &str, message: &str, default: &str) -> Option<String> {
    let template = prompt_template(title, message);
    let mut state = PromptState {
        default: default.to_owned(),
        result: None,
    };
    // SAFETY: the template is a well-formed DLGTEMPLATE, DWORD-aligned in its
    // `u32` buffer, and `state` outlives the modal loop that reads it.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(HINSTANCE::from);
        DialogBoxIndirectParamW(
            instance,
            template.as_ptr().cast::<DLGTEMPLATE>(),
            Some(owner),
            Some(prompt_proc),
            LPARAM(std::ptr::from_mut(&mut state) as isize),
        );
    }
    state.result
}

/// A DLGTEMPLATE with a message, a text field, OK and Cancel.
fn prompt_template(title: &str, message: &str) -> Vec<u32> {
    // Window and dialog styles (WinUser.h).
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_CHILD: u32 = 0x4000_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_BORDER: u32 = 0x0080_0000;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WS_TABSTOP: u32 = 0x0001_0000;
    const DS_SETFONT: u32 = 0x40;
    const DS_MODALFRAME: u32 = 0x80;
    const DS_CENTER: u32 = 0x0800;
    const ES_AUTOHSCROLL: u32 = 0x80;
    const BS_DEFPUSHBUTTON: u32 = 0x01;
    const BUTTON: u16 = 0x0080;
    const EDIT: u16 = 0x0081;
    const STATIC: u16 = 0x0082;

    fn double(words: &mut Vec<u16>, value: u32) {
        words.push(value as u16);
        words.push((value >> 16) as u16);
    }
    fn wide(words: &mut Vec<u16>, value: &str) {
        words.extend(value.encode_utf16());
        words.push(0);
    }
    fn item(words: &mut Vec<u16>, style: u32, rect: [u16; 4], id: u16, class: u16, label: &str) {
        if words.len() % 2 == 1 {
            words.push(0);
        }
        double(words, style | WS_CHILD | WS_VISIBLE);
        double(words, 0);
        words.extend(rect);
        words.push(id);
        words.extend([0xFFFF, class]);
        wide(words, label);
        words.push(0);
    }

    let mut words = Vec::new();
    double(
        &mut words,
        WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_CENTER | DS_SETFONT,
    );
    double(&mut words, 0);
    words.extend([4, 0, 0, 240, 96]);
    words.extend([0, 0]);
    wide(&mut words, title);
    words.push(9);
    wide(&mut words, "Segoe UI");
    item(&mut words, 0, [7, 7, 226, 36], 0xFFFF, STATIC, message);
    item(
        &mut words,
        ES_AUTOHSCROLL | WS_BORDER | WS_TABSTOP,
        [7, 48, 226, 14],
        PROMPT_EDIT as u16,
        EDIT,
        "",
    );
    item(
        &mut words,
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        [129, 72, 50, 14],
        1,
        BUTTON,
        "OK",
    );
    item(
        &mut words,
        WS_TABSTOP,
        [183, 72, 50, 14],
        2,
        BUTTON,
        "Cancel",
    );
    if words.len() % 2 == 1 {
        words.push(0);
    }
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u32::from(pair[0]) | (u32::from(pair[1]) << 16))
        .collect()
}

unsafe extern "system" fn prompt_proc(
    dialog: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    // SAFETY: `lparam` of WM_INITDIALOG is the `PromptState` `prompt` passed,
    // alive until `DialogBoxIndirectParamW` returns; it is kept in the
    // dialog's user data for WM_COMMAND.
    unsafe {
        match message {
            WM_INITDIALOG => {
                SetWindowLongPtrW(dialog, GWLP_USERDATA, lparam.0);
                let state = &*(lparam.0 as *const PromptState);
                let _ =
                    SetDlgItemTextW(dialog, PROMPT_EDIT, &HSTRING::from(state.default.as_str()));
                if let Ok(edit) = GetDlgItem(Some(dialog), PROMPT_EDIT) {
                    let _ = SetFocus(Some(edit));
                }
                // Focus is set; the dialog manager must not move it.
                0
            }
            WM_COMMAND => {
                let state = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut PromptState;
                match (wparam.0 & 0xFFFF) as i32 {
                    1 => {
                        let mut buffer = vec![0u16; 4096];
                        let length = GetDlgItemTextW(dialog, PROMPT_EDIT, &mut buffer) as usize;
                        if let Some(state) = state.as_mut() {
                            state.result = Some(String::from_utf16_lossy(&buffer[..length]));
                        }
                        let _ = EndDialog(dialog, 1);
                        1
                    }
                    2 => {
                        let _ = EndDialog(dialog, 0);
                        1
                    }
                    _ => 0,
                }
            }
            _ => 0,
        }
    }
}
