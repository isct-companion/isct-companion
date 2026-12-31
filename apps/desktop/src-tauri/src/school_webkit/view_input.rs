//! Which school view takes command keys, the keyboard focus and dropped files.
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{msg_send, sel, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSEvent, NSResponder, NSView};
use objc2_foundation::NSPoint;
use objc2_web_kit::WKWebView;
use std::ptr::null_mut;

/// A command key at a school view or popup. WKWebView alone keeps ⌘C and ⌘V
/// from the Edit menu in a popup (its context menu's Copy works), and wry's
/// main views answer no at once, so a page never sees ⌘B. The focused view
/// asks the menu first and gives `webkit` the rest; any other view leaves the
/// key to the one that has focus.
pub(super) fn key_equivalent(
    view: &NSView,
    event: &NSEvent,
    webkit: impl FnOnce() -> bool,
) -> bool {
    let this: &NSResponder = view;
    let focused = view
        .window()
        .and_then(|window| window.firstResponder())
        .is_some_and(|responder| std::ptr::eq(&*responder, this));
    focused
        && (NSApplication::sharedApplication(view.mtm())
            .mainMenu()
            .is_some_and(|menu| menu.performKeyEquivalent(event))
            || webkit())
}

static WEBKIT_KEY_EQUIVALENT: std::sync::OnceLock<objc2::runtime::Imp> = std::sync::OnceLock::new();

unsafe extern "C-unwind" fn main_view_key_equivalent(
    this: &AnyObject,
    selector: Sel,
    event: &NSEvent,
) -> Bool {
    // SAFETY: the class this is installed on is a WKWebView subclass.
    let view = unsafe { &*(this as *const AnyObject as *const NSView) };
    Bool::new(key_equivalent(view, event, || {
        let Some(original) = WEBKIT_KEY_EQUIVALENT.get() else {
            return false;
        };
        // SAFETY: the stored IMP is WKWebView's own `performKeyEquivalent:`.
        let original: unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent) -> Bool =
            unsafe { std::mem::transmute(*original) };
        unsafe { original(this, selector, event) }.as_bool()
    }))
}

/// wry's class, not the subclass key-value observing puts a view in while it
/// is watched: what is added to that one is gone once the watching ends. The
/// object names it itself; the subclass's own name has no fixed form.
fn wry_class(web_view: &WKWebView) -> &'static objc2::runtime::AnyClass {
    // SAFETY: every NSObject answers `class`, and classes are never freed.
    unsafe { msg_send![web_view, class] }
}

/// Replaces wry's `performKeyEquivalent:` on its class, once.
pub(super) fn ask_menu_first(web_view: &WKWebView) {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let selector = sel!(performKeyEquivalent:);
        let class = wry_class(web_view);
        let Some(method) = <WKWebView as objc2::ClassType>::class().instance_method(selector)
        else {
            log::error!("[school-web] command keys stay with wry's class");
            return;
        };
        let _ = WEBKIT_KEY_EQUIVALENT.set(method.implementation());
        // SAFETY: the replacement has the `BOOL (id, SEL, NSEvent *)` signature
        // of the method whose type encoding it is registered with.
        unsafe {
            objc2::ffi::class_replaceMethod(
                class as *const _ as *mut _,
                selector,
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent) -> Bool,
                    objc2::runtime::Imp,
                >(main_view_key_equivalent),
                objc2::ffi::method_getTypeEncoding(method),
            );
        }
    });
}

static WEBKIT_ACCEPTS_FIRST_RESPONDER: std::sync::OnceLock<objc2::runtime::Imp> =
    std::sync::OnceLock::new();

unsafe extern "C-unwind" fn accepts_first_responder(this: &AnyObject, selector: Sel) -> Bool {
    let hidden: bool = unsafe { msg_send![this, isHiddenOrHasHiddenAncestor] };
    if hidden {
        return Bool::NO;
    }
    let Some(original) = WEBKIT_ACCEPTS_FIRST_RESPONDER.get() else {
        return Bool::YES;
    };
    // SAFETY: the stored IMP is WKWebView's own `acceptsFirstResponder`.
    let original: unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool =
        unsafe { std::mem::transmute(*original) };
    unsafe { original(this, selector) }
}

static WEBKIT_DRAG_HIT_TEST: std::sync::OnceLock<objc2::runtime::Imp> = std::sync::OnceLock::new();

unsafe extern "C-unwind" fn drag_hit_test(
    this: &AnyObject,
    selector: Sel,
    point: *mut NSPoint,
    types: *mut AnyObject,
) -> *mut AnyObject {
    let hidden: bool = unsafe { msg_send![this, isHiddenOrHasHiddenAncestor] };
    if hidden {
        return null_mut();
    }
    let Some(original) = WEBKIT_DRAG_HIT_TEST.get() else {
        return null_mut();
    };
    // SAFETY: the stored IMP is WKWebView's own `_hitTest:dragTypes:`.
    let original: unsafe extern "C-unwind" fn(
        &AnyObject,
        Sel,
        *mut NSPoint,
        *mut AnyObject,
    ) -> *mut AnyObject = unsafe { std::mem::transmute(*original) };
    unsafe { original(this, selector, point, types) }
}

/// A school view the person left stays resident and hidden, keeping its
/// frame, and wry's view class answers two questions for it as if it were
/// shown:
///
/// - Its page may still load and focus a field (ASP.NET `WebForm_AutoFocus`).
///   WebKit then makes that view the window's first responder, and the
///   visible app stops receiving keys until it is clicked.
/// - WKWebView answers AppKit's drag hit test (`_hitTest:dragTypes:`) with
///   itself for any point in its frame, hidden or not. A hidden view above
///   the visible one in the window (教務Web opened after the LMS) took every
///   file dropped on the LMS draft area and tried to load it as a `file://`
///   page, which Core denies.
///
/// The class therefore refuses both while a view is hidden; a shown view
/// keeps WebKit's answers. It is installed once on the class.
pub(super) fn stay_out_while_hidden(web_view: &WKWebView) {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        // wry registers its class under a versioned module path.
        let class = wry_class(web_view);
        let selector = sel!(acceptsFirstResponder);
        let Some(method) = <WKWebView as objc2::ClassType>::class().instance_method(selector)
        else {
            return;
        };
        let _ = WEBKIT_ACCEPTS_FIRST_RESPONDER.set(method.implementation());
        // SAFETY: the replacement has the `BOOL (id, SEL)` signature of the
        // method whose type encoding it is registered with.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                class as *const _ as *mut _,
                selector,
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool,
                    objc2::runtime::Imp,
                >(accepts_first_responder),
                objc2::ffi::method_getTypeEncoding(method),
            )
        };
        if !added.as_bool() {
            log::error!(
                "[school-web] {} already defines acceptsFirstResponder; hidden views keep focus",
                class.name().to_string_lossy()
            );
        }
        let selector = sel!(_hitTest:dragTypes:);
        let Some(method) = <WKWebView as objc2::ClassType>::class().instance_method(selector)
        else {
            log::error!("[school-web] WKWebView has no drag hit test; hidden views may take drops");
            return;
        };
        let _ = WEBKIT_DRAG_HIT_TEST.set(method.implementation());
        // SAFETY: the replacement has the `NSView *(id, SEL, NSPoint *, NSSet *)`
        // signature of the method whose type encoding it is registered with.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                class as *const _ as *mut _,
                selector,
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(
                        &AnyObject,
                        Sel,
                        *mut NSPoint,
                        *mut AnyObject,
                    ) -> *mut AnyObject,
                    objc2::runtime::Imp,
                >(drag_hit_test),
                objc2::ffi::method_getTypeEncoding(method),
            )
        };
        if !added.as_bool() {
            log::error!(
                "[school-web] {} already defines _hitTest:dragTypes:; hidden views may take drops",
                class.name().to_string_lossy()
            );
        }
    });
}
