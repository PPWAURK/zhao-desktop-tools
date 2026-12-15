//! A switch the user can flip to stop a running installation or deck build.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const CANCELLED: &str = "Annulé";

#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// `Err(CANCELLED)` once cancelled, so long loops can use `?`.
    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(CANCELLED.to_string())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_running_and_stays_cancelled_for_every_clone() {
        let token = CancelToken::default();
        let clone = token.clone();
        assert!(token.check().is_ok());

        clone.cancel();

        assert!(token.is_cancelled());
        assert_eq!(token.check().unwrap_err(), CANCELLED);
    }
}
