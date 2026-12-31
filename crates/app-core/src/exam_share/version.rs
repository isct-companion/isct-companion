//! Whether the service still takes this version of the app.
use super::*;

const VERSION_RETRY: Duration = Duration::from_secs(60);

pub(super) struct VersionCheck {
    checked_at: SystemTime,
    compatible: bool,
    max_age: Duration,
}

impl VersionCheck {
    fn is_fresh(&self, now: SystemTime) -> bool {
        now.duration_since(self.checked_at)
            .is_ok_and(|age| age < self.max_age)
    }

    fn result(&self) -> Result<(), ExamError> {
        self.compatible.then_some(()).ok_or(ExamError::Unsupported)
    }
}

impl Turn<'_> {
    /// Refuses the action while the service needs a newer app.
    pub(super) async fn check_version(&mut self) -> Result<(), ExamError> {
        let result = interrupt(self.cancel, self.read_version()).await;
        self.apply_session_error(&result).await?;
        result
    }

    async fn read_version(&mut self) -> Result<(), ExamError> {
        let now = SystemTime::now();
        let known = self.session.version_check.as_ref();
        if let Some(check) = known.filter(|check| check.is_fresh(now)) {
            return check.result();
        }

        let (compatible, max_age) = match self.share.config().await {
            Ok(config) => {
                let minimum = config::min_app_version(&config)?;
                (is_compatible(&self.share.version, minimum)?, config::MAX_AGE)
            }
            // A failed refresh does not lock out a previously registered
            // account offline, or override a known minimum that blocked it.
            Err(error) if error.temporarily_unavailable() && self.session.is_registered() => {
                let known = self.session.version_check.as_ref();
                (known.is_none_or(|known| known.compatible), VERSION_RETRY)
            }
            Err(error) => return Err(error),
        };

        let check = VersionCheck {
            checked_at: SystemTime::now(),
            compatible,
            max_age,
        };
        let result = check.result();
        self.session.version_check = Some(check);
        result
    }
}

fn is_compatible(current: &str, minimum: Option<&str>) -> Result<bool, ExamError> {
    let Some(minimum) = minimum else {
        return Ok(true);
    };
    let current = current
        .split(['-', '+'])
        .next()
        .ok_or(ExamError::Response)?;
    let current = semver::Version::parse(current).map_err(|_| ExamError::Response)?;
    let minimum = semver::Version::parse(minimum).map_err(|_| ExamError::Response)?;
    Ok(current >= minimum)
}
