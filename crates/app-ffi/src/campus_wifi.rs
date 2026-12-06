//! One foreground operation over the Wi-Fi selected by the phone.
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
use crate::{error::coded, OperationResult};
use crate::{Operation, SdkError, Session};
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
use app_core::campus_wifi::{self, Network, Outcome, WifiError, WifiHttp};
use std::sync::Arc;

pub use app_core::campus_wifi::WifiReply;

#[uniffi::remote(Record)]
struct WifiReply {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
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

/// The network Android suggests to the system, which joins it in range.
#[derive(uniffi::Record)]
pub struct CampusWifiNetwork {
    pub ssid: String,
    pub passphrase: String,
}

#[uniffi::export]
pub fn campus_wifi_network() -> CampusWifiNetwork {
    CampusWifiNetwork {
        ssid: app_core::campus_wifi::SSID.into(),
        passphrase: app_core::campus_wifi::PASSPHRASE.into(),
    }
}

#[cfg(target_os = "android")]
struct AndroidHttp(Arc<dyn NativeWifiHttp>);

#[cfg(target_os = "android")]
impl WifiHttp for AndroidHttp {
    async fn request(&self, url: &url::Url, form: Option<String>) -> Result<WifiReply, WifiError> {
        self.0
            .request(url.to_string(), form)
            .await
            .map_err(|_| WifiError::Network)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
impl Session {
    /// `wifi` answers with the network the phone is on, joining first where
    /// the platform does, and the transport over it.
    fn wifi_login<H, F, Fut>(&self, wifi: Fut) -> Result<Arc<Operation>, SdkError>
    where
        H: WifiHttp + Send + 'static,
        F: FnOnce(std::net::Ipv4Addr) -> Result<H, WifiError> + Send + 'static,
        Fut: std::future::Future<Output = Result<(Network, F), SdkError>> + Send + 'static,
    {
        self.start(false, move |inner, _| async move {
            let (network, transport) = wifi.await?;
            let key = match network {
                // Android only: iOS joins first, and the system joins Android's suggestion in range.
                Network::Other => "tools.campusWifi.joinsWhenInRange",
                Network::ScienceTokyoX => "tools.campusWifi.scienceTokyoXNoSignIn",
                Network::Portal(address) => {
                    if app_core::DEMO {
                        return Err(crate::session::unavailable("Campus Wi-Fi"));
                    }
                    static SIGN_IN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
                    let _guard = SIGN_IN.try_lock().map_err(|_| SdkError::Busy {
                        detail: "busy".into(),
                    })?;
                    let outcome = match campus_wifi::saved_account(inner.core.auth.clone())
                        .await
                        .map_err(|error| coded(&error))?
                    {
                        Some(credentials) => {
                            let http = transport(address).map_err(|error| coded(&error))?;
                            campus_wifi::sign_in(&http, &credentials, |_| {})
                                .await
                                .map_err(|error| coded(&error))?
                        }
                        None => Outcome::NeedsAccount,
                    };
                    match outcome {
                        Outcome::SignedIn => "tools.campusWifi.signedInToScienceTokyo",
                        Outcome::AlreadyOnline => "tools.campusWifi.alreadyConnected",
                        Outcome::NeedsAccount => "tools.campusWifi.saveTheTokyoTechPortal",
                        Outcome::Rejected => "tools.campusWifi.thePortalRefusedTheTokyo",
                        Outcome::ScienceTokyoX => "tools.campusWifi.scienceTokyoXNoSignIn",
                    }
                }
            };
            Ok(OperationResult::Text { value: key.into() })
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
            use campus_wifi::apple;
            self.wifi_login(async move {
                let mut interface = interface.unwrap_or_default();
                let mut network = apple::network(&interface);
                // Off both campus networks, the phone joins ScienceTokyo first.
                if matches!(network, Network::Other) {
                    interface = join
                        .join(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
                        .await?;
                    let address = apple::wait_for_portal(&interface)
                        .await
                        .map_err(|error| coded(&error))?;
                    network = Network::Portal(address);
                }
                Ok((network, move |address| {
                    apple::client(&interface, address, None)
                }))
            })
        }
        #[cfg(not(any(target_os = "ios", target_os = "macos")))]
        {
            let _ = (interface, join);
            Err(crate::session::unavailable("Apple Wi-Fi interface"))
        }
    }

    /// Both the IP addresses and HTTP requests belong to the same Android network handle.
    pub fn campus_wifi_sign_in(
        &self,
        addresses: Vec<String>,
        http: Arc<dyn NativeWifiHttp>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(target_os = "android")]
        {
            let network =
                Network::from_addresses(addresses.iter().filter_map(|ip| ip.parse().ok()));
            self.wifi_login(async move { Ok((network, move |_| Ok(AndroidHttp(http)))) })
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (addresses, http);
            Err(crate::session::unavailable("Android Wi-Fi network"))
        }
    }
}
