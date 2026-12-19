use super::*;
use url::Url;

/// The Isct-Data lane's pause and backoff, and the demo's network gate, key on
/// `Host::IsctData`: the public index has to live on that host, or moving the
/// data leaves both pointing at a host nothing reads from.
#[test]
fn the_public_index_lives_on_the_isct_data_host() {
    let index = Url::parse(crate::reference_refresh::PUBLIC_INDEX).unwrap();
    assert_eq!(Host::of(&index), Some(Host::IsctData));
}
