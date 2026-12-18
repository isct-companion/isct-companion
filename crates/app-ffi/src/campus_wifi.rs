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

/// Android asks the person to keep ScienceTokyo among their own saved
/// networks, through the system's own dialog. True once it is saved, or was
/// already. An app's own network suggestion would be a second ScienceTokyo
/// with its own MAC address, which the sign-in page treats as another device.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWifiSave: Send + Sync {
    async fn save(&self, ssid: String, passphrase: String) -> Result<bool, SdkError>;
}

#[cfg(target_os = "android")]
struct AndroidHttp(Arc<dyn NativeWifiHttp>);

#[cfg(target_os = "android")]
impl WifiHttp for AndroidHttp {
    async fn request(&self, url: &url::Url, form: Option<String>) -> Result<WifiReply, WifiError> {
        self.0
            .request(url.to_string(), form)
            .await
            .map_err(|error| {
                log::warn!("[campus-wifi] {}: {error}", campus_wifi::place(url));
                WifiError::Network
            })
    }
}

#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
impl Session {
    /// `wifi` answers with the network the phone is on, joining first where
    /// the platform does, and the transport over it. Off both campus networks,
    /// Android asks `save` to keep ScienceTokyo; iOS has joined it by then.
    fn wifi_login<H, F, Fut>(
        &self,
        wifi: Fut,
        save: Option<Arc<dyn NativeWifiSave>>,
    ) -> Result<Arc<Operation>, SdkError>
    where
        H: WifiHttp + Send + 'static,
        F: FnOnce(std::net::Ipv4Addr) -> Result<H, WifiError> + Send + 'static,
        Fut: std::future::Future<Output = Result<(Network, F), SdkError>> + Send + 'static,
    {
        self.start(false, move |inner, _| async move {
            let result = Self::wifi_key(inner, wifi, save).await;
            match &result {
                Ok(key) => log::info!("[campus-wifi] {key}"),
                Err(error) => log::warn!("[campus-wifi] failed: {error}"),
            }
            Ok(OperationResult::Text {
                value: result?.into(),
            })
        })
    }

    /// The message key one tap ends with.
    async fn wifi_key<H, F, Fut>(
        inner: Arc<crate::session::Inner>,
        wifi: Fut,
        save: Option<Arc<dyn NativeWifiSave>>,
    ) -> Result<&'static str, SdkError>
    where
        H: WifiHttp + Send + 'static,
        F: FnOnce(std::net::Ipv4Addr) -> Result<H, WifiError> + Send + 'static,
        Fut: std::future::Future<Output = Result<(Network, F), SdkError>> + Send + 'static,
    {
        let (network, transport) = wifi.await?;
        log::info!(
            "[campus-wifi] on {}",
            match network {
                Network::Portal(_) => "ScienceTokyo",
                Network::ScienceTokyoX => "ScienceTokyoX",
                Network::Other => "neither campus network",
            }
        );
        let key = match network {
            Network::Other => match save {
                Some(save) => {
                    let saved = save
                        .save(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
                        .await?;
                    log::info!("[campus-wifi] ScienceTokyo saved: {saved}");
                    if saved {
                        "tools.campusWifi.savedTapOnceConnected"
                    } else {
                        "tools.campusWifi.notSaved"
                    }
                }
                None => "tools.campusWifi.notOnCampusWifi",
            },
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
        Ok(key)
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
            use campus_wifi::bound;
            self.wifi_login(
                async move {
                    let mut interface = interface.unwrap_or_default();
                    let mut network = bound::network(&interface);
                    // Off both campus networks, the phone joins ScienceTokyo first.
                    if matches!(network, Network::Other) {
                        interface = join
                            .join(campus_wifi::SSID.into(), campus_wifi::PASSPHRASE.into())
                            .await?;
                        let address = bound::wait_for_portal(&interface)
                            .await
                            .map_err(|error| coded(&error))?;
                        network = Network::Portal(address);
                    }
                    Ok((network, move |address| {
                        bound::client(&interface, address, None)
                    }))
                },
                None,
            )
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
            let network =
                Network::from_addresses(addresses.iter().filter_map(|ip| ip.parse().ok()));
            self.wifi_login(
                async move { Ok((network, move |_| Ok(AndroidHttp(http)))) },
                Some(save),
            )
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (addresses, http, save);
            Err(crate::session::unavailable("Android Wi-Fi network"))
        }
    }
}
