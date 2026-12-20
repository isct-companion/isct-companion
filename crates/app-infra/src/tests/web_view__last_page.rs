//! The record of the last page on disk.
use super::*;

#[test]
fn the_last_page_is_read_back_until_it_is_forgotten() {
    let path = std::env::temp_dir().join(format!("last-page-{}.json", uuid::Uuid::new_v4()));
    let page = LastPage {
        site: "site".to_owned(),
        url: "https://site.test/1".into(),
    };
    page.write(&path).unwrap();
    let read = LastPage::<String>::read(&path).unwrap();
    assert_eq!((read.site, read.url), (page.site, page.url));
    forget_last_page(&path).unwrap();
    assert!(LastPage::<String>::read(&path).is_none());
    forget_last_page(&path).unwrap();
}
