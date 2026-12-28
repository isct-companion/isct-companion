//! The configuration a school view is built with, in place of the one wry
//! would make: its data store, and no sound before the person acts. A page
//! that starts WebAudio by itself holds an audio device open, which keeps the
//! Mac awake until the app quits.

use crate::school_browser_native::SCHOOL_DATA_STORE;
use objc2::rc::Retained;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSObject, NSUUID};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

define_class!(
    /// Keeps `Audio` whatever is asked: wry lets every page start any media
    /// (`autoplay`, on by default, and tauri has no switch for it). Muted
    /// video still plays by itself.
    ///
    /// WebKit copies a configuration into its web view and into the one it
    /// offers for a popup. The value is WebKit's own, stored through `super`,
    /// so either copy carries it whichever class it has.
    // SAFETY: WKWebViewConfiguration has no subclassing requirements; this
    // class has no ivars, so WebKit's `copyWithZone:` makes a whole one, and
    // no `Drop`.
    #[unsafe(super(WKWebViewConfiguration, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct SchoolViewConfiguration;

    impl SchoolViewConfiguration {
        #[unsafe(method(setMediaTypesRequiringUserActionForPlayback:))]
        fn set_media_types_requiring_user_action(&self, _asked: WKAudiovisualMediaTypes) {
            // SAFETY: WKWebViewConfiguration's own setter, with its argument type.
            unsafe {
                msg_send![
                    super(self),
                    setMediaTypesRequiringUserActionForPlayback: WKAudiovisualMediaTypes::Audio
                ]
            }
        }
    }
);

/// The school views' persistent store.
pub(crate) fn school_store(mtm: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
    let identifier = NSUUID::from_bytes(SCHOOL_DATA_STORE);
    // SAFETY: on the main thread (`mtm`), with a non-zero identifier.
    unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, mtm) }
}

/// A new configuration for one view; sharing one would share its content
/// controller, and so its scripts. wry leaves the data store of a given
/// configuration as it is, so it is set here: the school store, or for a view
/// `apart` one of its own in memory.
pub(crate) fn configuration(
    mtm: MainThreadMarker,
    apart: bool,
) -> Retained<WKWebViewConfiguration> {
    let configuration = mtm.alloc::<SchoolViewConfiguration>().set_ivars(());
    // SAFETY: `init` is the superclass's designated initializer.
    let configuration: Retained<SchoolViewConfiguration> =
        unsafe { msg_send![super(configuration), init] };
    // SAFETY: on the main thread (`mtm`).
    unsafe {
        let store = if apart {
            WKWebsiteDataStore::nonPersistentDataStore(mtm)
        } else {
            school_store(mtm)
        };
        configuration.setWebsiteDataStore(&store);
        configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::Audio);
    }
    configuration.into_super()
}

/// Notices in development when a view or popup was built without the policy,
/// as after a wry upgrade that no longer takes the configuration given.
pub(super) fn debug_assert_quiet(web_view: &WKWebView) {
    debug_assert_eq!(
        // SAFETY: a live web view, which only the main thread can hold.
        unsafe {
            web_view
                .configuration()
                .mediaTypesRequiringUserActionForPlayback()
        },
        WKAudiovisualMediaTypes::Audio,
        "a school page may start sound by itself"
    );
}
