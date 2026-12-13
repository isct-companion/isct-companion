//! GetAccess's verdict on a Tokyo Tech identity, which needs no school page
//! beyond its address and the absence of the portal menu.
use super::*;

// GetAccess decides the Tokyo Tech account (d/jbch5b): a sign-in route is
// signed out by its address alone, the resource list needs its menu, and
// any other page is no verdict.
#[test]
fn the_resource_list_decides_a_tokyo_tech_identity() {
    for url in [
        "https://portal.nap.gsic.titech.ac.jp/portal.pl",
        "https://portal.titech.ac.jp/",
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/Login?Template=userpass_key",
    ] {
        assert_eq!(
            resource_list_at(url),
            Some(ResourceList::SignedOut),
            "{url}"
        );
        assert_eq!(resource_list("", url), ResourceList::SignedOut, "{url}");
    }
    let list = "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja";
    assert_eq!(resource_list_at(list), None);
    // No menu on the page: no verdict either way.
    assert_eq!(resource_list("", list), ResourceList::Unknown);
    assert_eq!(
        resource_list("", "https://kyomu0.gakumu.titech.ac.jp/titech/Error.aspx"),
        ResourceList::Unknown
    );
}
