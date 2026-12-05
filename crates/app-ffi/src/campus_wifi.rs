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
    fn wifi_login<H, F>(&self, network: Network, transport: F) -> Result<Arc<Operation>, SdkError>
    where
        H: WifiHttp + Send + 'static,
        F: FnOnce(std::net::Ipv4Addr) -> Result<H, WifiError> + Send + 'static,
    {
        self.start(false, move |inner, _| async move {
            let key = match network {
                Network::Other => "tools.campusWifi.joinInSettings",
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
    /// Network.framework supplies the phone's physical Wi-Fi interface.
    pub fn campus_wifi_on_interface(
        &self,
        interface: Option<String>,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(any(target_os = "ios", target_os = "macos"))]
        {
            use campus_wifi::apple;
            let interface = interface.unwrap_or_default();
            self.wifi_login(apple::network(&interface), move |address| {
                apple::client(&interface, address, None)
            })
        }
        #[cfg(not(any(target_os = "ios", target_os = "macos")))]
        {
            let _ = interface;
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
            self.wifi_login(network, move |_| Ok(AndroidHttp(http)))
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (addresses, http);
            Err(crate::session::unavailable("Android Wi-Fi network"))
        }
    }
}
