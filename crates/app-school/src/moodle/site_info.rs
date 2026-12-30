//! What `core_webservice_get_site_info` says of the site and of the token's
//! user.
use super::{
    fields::{id, integer, text},
    MoodleError,
};
use app_rules::school::lms::LMS_WWWROOT;
use serde_json::Value;

pub(super) struct SiteInfo {
    pub(super) language: String,
    /// The site's address, without a slash at its end.
    pub(super) site: String,
    /// The largest file this user may upload; 0 when the site sets none.
    pub(super) max_upload_bytes: u64,
    user_id: Option<u64>,
}

impl SiteInfo {
    pub(super) fn parse(answer: &Value) -> Self {
        let site = text(answer, "siteurl").unwrap_or(LMS_WWWROOT);
        Self {
            language: text(answer, "lang").unwrap_or_default().to_owned(),
            site: site.trim_end_matches('/').to_owned(),
            max_upload_bytes: integer(answer, "usermaxuploadfilesize").max(0) as u64,
            user_id: id(answer, "userid"),
        }
    }

    pub(super) fn user_id(&self) -> Result<u64, MoodleError> {
        self.user_id.ok_or(MoodleError::Malformed("site user"))
    }
}
