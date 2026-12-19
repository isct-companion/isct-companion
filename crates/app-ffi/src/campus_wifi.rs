//! One foreground campus Wi-Fi sign-in over the Wi-Fi the phone selects. Core
//! runs it (`campus_wifi::connect`); the native callbacks here are its ports.
#[cfg(any(target_os = "ios", target_os = "android"))]
use crate::{error::coded, OperationResult};
use crate::{Operation, SdkError, Session};
#[cfg(target_os = "android")]
use app_core::campus_wifi::WifiHttp;
#[cfg(any(target_os = "ios", target_os = "android"))]
use app_core::campus_wifi::{self, AddressChanges, Joined, Network, WifiError, WifiPorts};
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
}

/// The key of an outcome's copy in the shared locale catalogs.
#[uniffi::export]
pub fn campus_wifi_copy_key(outcome: CampusWifiOutcome) -> String {
    outcome.copy_key().into()
}

/// Shows the stage a sign-in has reached, as the key of its copy.
#[uniffi::export(rust, foreign)]
pub trait NativeWifiProgress: Send + Sync {
    fn show(&self, copy_key: String);
}

/// iOS joins ScienceTokyo (NEHotspotConfiguration) and answers with the Wi-Fi
/// interface it then uses. A declined prompt fails with `cancelled`.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWifiJoin: Send + Sync {
    async fn join(&self, ssid: String, passphrase: String) -> Result<String, SdkError>;
}

/// The phone's Wi-Fi as Android's `ConnectivityManager` tracks it during one
/// sign-in: its addresses, their changes, and HTTP over that same `Network`.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeAndroidWifi: Send + Sync {
    /// The addresses of the Wi-Fi network now; none when there is none.
    fn addresses(&self) -> Vec<String>;
    /// Returns once the Wi-Fi network or its addresses change.
    async fn changed(&self) -> Result<(), SdkError>;
    /// Keeps ScienceTokyo among the person's own saved networks through the
    /// system's dialog, or finds it already kept; a declined dialog fails with
    /// `cancelled`. An app's own network suggestion would be a second
    /// ScienceTokyo with its own MAC address, which the sign-in page treats as
    /// another device.
    async fn save(&self, ssid: String, passphrase: String) -> Result<(), SdkError>;
    async fn request(&self, url: String, form: Option<String>) -> Result<WifiReply, SdkError>;
}

/// A native port's failure keeps the code the shell gave it.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn platform(error: SdkError) -> WifiError {
    WifiError::Platform(error.failure())
}

/// The phone's Wi-Fi interface from Network.framework. A join can move the
/// phone to another interface, which the client then binds to.
#[cfg(target_os = "ios")]
struct AppleWifi {
    interface: std::sync::Mutex<String>,
    join: Arc<dyn NativeWifiJoin>,
}

#[cfg(target_os = "ios")]
impl AppleWifi {
    fn interface(&self) -> String {
        self.interface
            .lock()
            .map(|name| name.clone())
            .unwrap_or_default()
    }
}

/// iOS tells an app nothing when an address arrives, so a join looks again
/// every half second.
#[cfg(target_os = "ios")]
struct Poll;

#[cfg(target_os = "ios")]
impl AddressChanges for Poll {
    async fn next(&mut self) -> Result<(), WifiError> {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        Ok(())
    }
}

#[cfg(target_os = "ios")]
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
        let address = campus_wifi::lease(|| campus_wifi::bound::addresses(&interface), &mut Poll)
            .await?
            .ok_or(WifiError::NoAddress)?;
        if let Ok(mut current) = self.interface.lock() {
            *current = interface;
        }
        Ok(Joined::Address(address))
    }

    fn http(&self, address: std::net::Ipv4Addr) -> Result<campus_wifi::bound::Client, WifiError> {
        campus_wifi::bound::client(&self.interface(), address, None)
    }
}

#[cfg(target_os = "android")]
struct AndroidWifi(Arc<dyn NativeAndroidWifi>);

#[cfg(target_os = "android")]
impl AndroidWifi {
    fn addresses(&self) -> Vec<std::net::IpAddr> {
        self.0
            .addresses()
            .iter()
            .filter_map(|ip| ip.parse().ok())
            .collect()
    }
}

#[cfg(target_os = "android")]
struct AndroidChanges<'a>(&'a dyn NativeAndroidWifi);

#[cfg(target_os = "android")]
impl AddressChanges for AndroidChanges<'_> {
    async fn next(&mut self) -> Result<(), WifiError> {
        self.0.changed().await.map_err(platform)
    }
}

#[cfg(target_os = "android")]
struct AndroidHttp(Arc<dyn NativeAndroidWifi>);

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
        Network::from_addresses(self.addresses())
    }

    /// Android cannot join for the app: it keeps the network, and the system
    /// moves onto it when it chooses, usually within seconds.
    async fn join(&self) -> Result<Joined, WifiError> {
        self.0
            .save(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
            .await
            .map_err(platform)?;
        let mut changes = AndroidChanges(&*self.0);
        Ok(campus_wifi::lease(|| self.addresses(), &mut changes)
            .await?
            .map_or(Joined::Saved, Joined::Address))
    }

    fn http(&self, _: std::net::Ipv4Addr) -> Result<AndroidHttp, WifiError> {
        Ok(AndroidHttp(self.0.clone()))
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
impl Session {
    fn campus_wifi(
        &self,
        wifi: impl WifiPorts + Send + 'static,
        progress: Arc<dyn NativeWifiProgress>,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |inner, _| async move {
            let step = |step: campus_wifi::Step| progress.show(step.copy_key().into());
            // Phones never leave ScienceTokyoX: it needs no sign-in.
            let outcome = campus_wifi::connect(&wifi, inner.core.auth.clone(), false, step)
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
        progress: Arc<dyn NativeWifiProgress>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(target_os = "ios")]
        {
            let wifi = AppleWifi {
                interface: std::sync::Mutex::new(interface.unwrap_or_default()),
                join,
            };
            self.campus_wifi(wifi, progress)
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = (interface, join, progress);
            Err(crate::session::unavailable("Apple Wi-Fi interface"))
        }
    }

    /// `wifi` keeps ScienceTokyo when the phone is on neither campus network,
    /// then Core waits for the phone to move onto it.
    pub fn campus_wifi_sign_in(
        &self,
        wifi: Arc<dyn NativeAndroidWifi>,
        progress: Arc<dyn NativeWifiProgress>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(target_os = "android")]
        {
            self.campus_wifi(AndroidWifi(wifi), progress)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (wifi, progress);
            Err(crate::session::unavailable("Android Wi-Fi network"))
        }
    }
}
