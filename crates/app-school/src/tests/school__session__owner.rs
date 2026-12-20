use super::{Owner, Permit};
use app_infra::lock::Guarded;

impl Permit {
    /// Issue a real permit for the account generation used by the submission tests.
    #[allow(clippy::expect_used)]
    pub(crate) fn for_test(generation: u64) -> Self {
        let owner = Owner::new();
        owner.0.state.guard().generation = generation;
        owner.permit().expect("a new account admits operations")
    }
}
