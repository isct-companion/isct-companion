//! WebView2 raises these events on its UI thread. Defer the native modal loop
//! until the event returns, keeping the COM request and its reply on that thread.
use super::Interim;
use crate::native_text;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    sync::mpsc,
};
use webview2_com::{
    take_pwstr, Microsoft::Web::WebView2::Win32::*, ScriptDialogOpeningEventHandler,
};
use windows::{
    core::{Result as WinResult, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

impl Interim {
    pub(crate) fn install_dialogs(&self, view: &tauri::Webview) -> Result<(), String> {
        let host = self.clone();
        let (send, receive) = mpsc::channel();
        view.with_webview(move |platform| {
            // SAFETY: with_webview supplies the live controller on its owning STA.
            let result = unsafe {
                let controller = platform.controller();
                (|| -> WinResult<()> {
                    let mut parent = HWND::default();
                    controller.ParentWindow(&mut parent)?;
                    let web = controller.CoreWebView2()?;
                    let handler =
                        ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
                            if let Some(args) = args {
                                request(&host, parent, args)?;
                            }
                            Ok(())
                        }));
                    web.add_ScriptDialogOpening(&handler, &mut 0)?;
                    web.Settings()?.SetAreDefaultScriptDialogsEnabled(false)
                })()
            };
            let _ = send.send(result.map_err(|e| e.to_string()));
        })
        .map_err(|e| e.to_string())?;
        receive.recv().map_err(|e| e.to_string())?
    }

    fn visible(&self, parent: HWND) -> bool {
        self.native
            .upgrade()
            .and_then(|n| n.listener())
            .is_some_and(|listener| listener.can_present_ui(self.view))
            && unsafe {
                IsWindowVisible(parent).as_bool()
                    && !IsIconic(GetAncestor(parent, GA_ROOT)).as_bool()
            }
    }
}

type Args = ICoreWebView2ScriptDialogOpeningEventArgs;

struct Dialog {
    host: Interim,
    parent: HWND,
    args: Args,
    reply: ICoreWebView2Deferral,
    kind: COREWEBVIEW2_SCRIPT_DIALOG_KIND,
    labels: &'static native_text::NativeText,
    input: String,
}

thread_local! {
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static PENDING: RefCell<VecDeque<Dialog>> = const { RefCell::new(VecDeque::new()) };
    static OPEN: RefCell<Option<(HWND, Interim, HWND)>> = const { RefCell::new(None) };
}

pub(crate) fn dismiss_hidden() {
    let hidden = OPEN.with_borrow(|open| {
        open.as_ref()
            .and_then(|(dialog, host, parent)| (!host.visible(*parent)).then_some(*dialog))
    });
    if let Some(dialog) = hidden {
        unsafe {
            let _ = EndDialog(dialog, IDCANCEL.0 as isize);
        }
    }
}

fn request(host: &Interim, parent: HWND, args: Args) -> WinResult<()> {
    let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
    unsafe { args.Kind(&mut kind)? };
    if !host.visible(parent) {
        if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD {
            unsafe { args.Accept()? };
        }
        return Ok(());
    }
    let Some(app) = host.native.upgrade().and_then(|n| n.app().ok()) else {
        return Ok(());
    };
    let dialog = Dialog {
        host: host.clone(),
        parent,
        kind,
        labels: native_text::current(&app),
        reply: unsafe { args.GetDeferral()? },
        args,
        input: String::new(),
    };
    // One posted UI turn. Starting DialogBox inside the WebView2 callback
    // would re-enter WebView2's message loop.
    if !DRAINING.replace(true)
        && unsafe { SetTimer(None, 0, USER_TIMER_MINIMUM, Some(show_pending)) } == 0
    {
        DRAINING.set(false);
        return Err(windows::core::Error::from_thread());
    }
    PENDING.with_borrow_mut(|queue| queue.push_back(dialog));
    Ok(())
}

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            let _ = self.reply.Complete();
        }
    }
}

unsafe extern "system" fn show_pending(_: HWND, _: u32, timer: usize, _: u32) {
    let _ = KillTimer(None, timer);
    while let Some(mut dialog) = PENDING.with_borrow_mut(VecDeque::pop_front) {
        if let Err(error) = dialog.show() {
            log::warn!("[school-web] script dialog: {error}");
        }
    }
    DRAINING.set(false);
}

impl Dialog {
    unsafe fn show(&mut self) -> WinResult<()> {
        let mut accepted = false;
        if self.host.visible(self.parent) {
            let module = GetModuleHandleW(None)?;
            let result = DialogBoxParamW(
                Some(module.into()),
                PCWSTR(201 as *const u16),
                Some(GetAncestor(self.parent, GA_ROOT)),
                Some(dialog_proc),
                LPARAM(self as *mut Self as isize),
            );
            OPEN.take();
            if result == -1 {
                return Err(windows::core::Error::from_thread());
            }
            accepted = result == IDOK.0 as isize;
        }
        if !self.host.visible(self.parent) {
            accepted = self.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD;
        }
        if accepted {
            if self.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT {
                self.args.SetResultText(&HSTRING::from(&self.input))?;
            }
            self.args.Accept()?;
        }
        Ok(())
    }

    unsafe fn text(&self, get: unsafe fn(&Args, *mut PWSTR) -> WinResult<()>) -> WinResult<String> {
        let mut value = PWSTR::null();
        get(&self.args, &mut value)?;
        Ok(take_pwstr(value))
    }

    unsafe fn populate(&self, window: HWND) -> WinResult<()> {
        let origin = url::Url::parse(&self.text(Args::Uri)?)
            .ok()
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_default();
        SetWindowTextW(window, &HSTRING::from(origin))?;
        let leave = self.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD;
        let message = if leave {
            self.labels.label("web.leaveThisPage").into()
        } else {
            self.text(Args::Message)?
        };
        SetDlgItemTextW(window, 101, &HSTRING::from(message))?;
        let input = GetDlgItem(Some(window), 102)?;
        if self.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT {
            SetWindowTextW(input, &HSTRING::from(self.text(Args::DefaultText)?))?;
        } else {
            let _ = ShowWindow(input, SW_HIDE);
        }
        let ok = self
            .labels
            .label(if leave { "web.leave" } else { "common.ok" });
        SetDlgItemTextW(window, IDOK.0, &HSTRING::from(ok))?;
        if self.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT {
            let _ = ShowWindow(GetDlgItem(Some(window), IDCANCEL.0)?, SW_HIDE);
        } else {
            let cancel = self
                .labels
                .label(if leave { "web.stay" } else { "common.cancel" });
            SetDlgItemTextW(window, IDCANCEL.0, &HSTRING::from(cancel))?;
        }
        Ok(())
    }
}

// The dialog manager owns keyboard navigation, Enter and Escape. Its init
// parameter borrows the request only for the duration of DialogBoxParamW.
unsafe extern "system" fn dialog_proc(
    window: HWND,
    message: u32,
    word: WPARAM,
    param: LPARAM,
) -> isize {
    match message {
        WM_INITDIALOG => {
            let dialog = &*(param.0 as *const Dialog);
            SetWindowLongPtrW(window, GWLP_USERDATA, param.0);
            OPEN.replace(Some((window, dialog.host.clone(), dialog.parent)));
            if let Err(error) = dialog.populate(window) {
                log::warn!("[school-web] script dialog controls: {error}");
                let _ = EndDialog(window, IDCANCEL.0 as isize);
            }
            1
        }
        WM_COMMAND => {
            let button = (word.0 & 0xffff) as i32;
            if button != IDOK.0 && button != IDCANCEL.0 {
                return 0;
            }
            let dialog = &mut *(GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Dialog);
            if button == IDOK.0 && dialog.kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT {
                if let Ok(edit) = GetDlgItem(Some(window), 102) {
                    let mut buffer = vec![0; GetWindowTextLengthW(edit) as usize + 1];
                    let len = GetWindowTextW(edit, &mut buffer) as usize;
                    dialog.input = String::from_utf16_lossy(&buffer[..len]);
                }
            }
            let _ = EndDialog(window, button as isize);
            1
        }
        _ => 0,
    }
}
