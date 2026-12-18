//! One foreground campus Wi-Fi sign-in over the Wi-Fi the phone selects. Core
//! runs it (`campus_wifi::connect`); the native callbacks here are its ports.
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
use crate::{error::coded, OperationResult};
use crate::{Operation, SdkError, Session};
#[cfg(target_os = "android")]
use app_core::campus_wifi::WifiHttp;
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
use app_core::campus_wifi::{self, Joined, Network, WifiError, WifiPorts};
use std::sync::Arc;

pub use app_core::campus_wifi::{CampusWifiOutcome, WifiReply};

#[uniffi::remote(Record)]
struct WifiReply {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
}

#[uniffi::remote(Enum)]
enum CampusWifiOutcome {
    SignedIn,
    AlreadyOnline,
    NeedsAccount,
    Rejected,
    ScienceTokyoX,
    Saved,
    NotSaved,
}

/// The key of an outcome's copy in the shared locale catalogs.
#[uniffi::export]
pub fn campus_wifi_copy_key(outcome: CampusWifiOutcome) -> String {
    outcome.copy_key().into()
}

#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWifiHttp: Send + Sync {
    async fn request(&self, url: String, form: Option<String>) -> Result<WifiReply, SdkError>;
}

/// iOS joins ScienceTokyo (NEHotspotConfiguration) and answers with the Wi-Fi
/// interface it then uses.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWifiJoin: Send + Sync {
    async fn join(&self, ssid: String, passphrase: String) -> Result<String, SdkError>;
}

/// Android asks the person to keep ScienceTokyo among their own saved
/// networks, through the system's own dialog. True once it is saved, or was
/// already. An app's own network suggestion would be a second ScienceTokyo
/// with its own MAC address, which the sign-in page treats as another device.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWifiSave: Send + Sync {
    async fn save(&self, ssid: String, passphrase: String) -> Result<bool, SdkError>;
}

/// A native port's failure keeps the code the shell gave it.
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
fn platform(error: SdkError) -> WifiError {
    WifiError::Platform(error.failure())
}

/// The phone's Wi-Fi interface from Network.framework. A join can move the
/// phone to another interface, which the client then binds to.
#[cfg(any(target_os = "ios", target_os = "macos"))]
struct AppleWifi {
    interface: std::sync::Mutex<String>,
    join: Arc<dyn NativeWifiJoin>,
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
impl AppleWifi {
    fn interface(&self) -> String {
        self.interface
            .lock()
            .map(|name| name.clone())
            .unwrap_or_default()
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
impl WifiPorts for AppleWifi {
    type Http = campus_wifi::bound::Client;

    fn network(&self) -> Network {
        campus_wifi::bound::network(&self.interface())
    }

    async fn join(&self) -> Result<Joined, WifiError> {
        let interface = self
            .join
            .join(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
            .await
            .map_err(platform)?;
        let address = campus_wifi::bound::wait_for_portal(&interface).await?;
        if let Ok(mut current) = self.interface.lock() {
            *current = interface;
        }
        Ok(Joined::Address(address))
    }

    fn http(&self, address: std::net::Ipv4Addr) -> Result<campus_wifi::bound::Client, WifiError> {
        campus_wifi::bound::client(&self.interface(), address, None)
    }
}

/// The addresses and HTTP of one Android `Network` handle.
#[cfg(target_os = "android")]
struct AndroidWifi {
    addresses: Vec<std::net::IpAddr>,
    http: Arc<dyn NativeWifiHttp>,
    save: Arc<dyn NativeWifiSave>,
}

#[cfg(target_os = "android")]
struct AndroidHttp(Arc<dyn NativeWifiHttp>);

#[cfg(target_os = "android")]
impl WifiHttp for AndroidHttp {
    async fn request(&self, url: &url::Url, form: Option<String>) -> Result<WifiReply, WifiError> {
        self.0
            .request(url.to_string(), form)
            .await
            .map_err(|error| WifiError::Network(error.failure().detail))
    }
}

#[cfg(target_os = "android")]
impl WifiPorts for AndroidWifi {
    type Http = AndroidHttp;

    fn network(&self) -> Network {
        Network::from_addresses(self.addresses.iter().copied())
    }

    /// Android cannot join for the app; it can only keep the network.
    async fn join(&self) -> Result<Joined, WifiError> {
        let saved = self
            .save
            .save(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
            .await
            .map_err(platform)?;
        Ok(if saved {
            Joined::Saved
        } else {
            Joined::NotSaved
        })
    }

    fn http(&self, _: std::net::Ipv4Addr) -> Result<AndroidHttp, WifiError> {
        Ok(AndroidHttp(self.http.clone()))
    }
}

#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
impl Session {
    fn campus_wifi(
        &self,
        wifi: impl WifiPorts + Send + 'static,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |inner, _| async move {
            // Phones never leave ScienceTokyoX: it needs no sign-in.
            let outcome = campus_wifi::connect(&wifi, inner.core.auth.clone(), false, |_| {})
                .await
                .map_err(|error| coded(&error))?;
            log::info!("[campus-wifi] {outcome:?}");
            Ok(OperationResult::CampusWifi { outcome })
        })
    }
}

#[uniffi::export]
impl Session {
    /// Network.framework supplies the phone's physical Wi-Fi interface; `join`
    /// brings the phone onto ScienceTokyo when it is on neither campus network.
    pub fn campus_wifi_on_interface(
        &self,
        interface: Option<String>,
        join: Arc<dyn NativeWifiJoin>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(any(target_os = "ios", target_os = "macos"))]
        {
            self.campus_wifi(AppleWifi {
                interface: std::sync::Mutex::new(interface.unwrap_or_default()),
                join,
            })
        }
        #[cfg(not(any(target_os = "ios", target_os = "macos")))]
        {
            let _ = (interface, join);
            Err(crate::session::unavailable("Apple Wi-Fi interface"))
        }
    }

    /// Both the IP addresses and HTTP requests belong to the same Android
    /// network handle; `save` keeps ScienceTokyo when the phone is on neither
    /// campus network.
    pub fn campus_wifi_sign_in(
        &self,
        addresses: Vec<String>,
        http: Arc<dyn NativeWifiHttp>,
        save: Arc<dyn NativeWifiSave>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(target_os = "android")]
        {
            log::info!("[campus-wifi] the Wi-Fi has {} addresses", addresses.len());
            self.campus_wifi(AndroidWifi {
                addresses: addresses.iter().filter_map(|ip| ip.parse().ok()).collect(),
                http,
                save,
            })
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (addresses, http, save);
            Err(crate::session::unavailable("Android Wi-Fi network"))
        }
    }
}
