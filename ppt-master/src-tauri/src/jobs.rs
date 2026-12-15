//! Only one long job (installation or deck build) runs at a time; this keeps track of it.

use std::sync::{Arc, Mutex};

use crate::cancel::CancelToken;

pub const BUSY: &str = "Une autre tâche est déjà en cours. Attendez qu'elle se termine.";

#[derive(Clone, Default)]
pub struct Jobs {
    current: Arc<Mutex<Option<CancelToken>>>,
}

/// Held while a job runs; dropping it frees the slot.
pub struct JobGuard {
    jobs: Jobs,
    pub cancel: CancelToken,
}

impl Jobs {
    pub fn start(&self) -> Result<JobGuard, String> {
        let mut current = self.current.lock().map_err(|_| "État interne invalide".to_string())?;
        if current.is_some() {
            return Err(BUSY.to_string());
        }
        let cancel = CancelToken::default();
        *current = Some(cancel.clone());
        Ok(JobGuard { jobs: self.clone(), cancel })
    }

    /// Stops the running job, if any. Returns whether there was one.
    pub fn cancel(&self) -> bool {
        match self.current.lock().ok().and_then(|c| c.clone()) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    pub fn is_running(&self) -> bool {
        self.current.lock().map(|c| c.is_some()).unwrap_or(false)
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        if let Ok(mut current) = self.jobs.current.lock() {
            *current = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_second_job_until_the_first_one_ends() {
        let jobs = Jobs::default();
        let first = jobs.start().unwrap();

        assert_eq!(jobs.start().err().unwrap(), BUSY);
        assert!(jobs.is_running());

        drop(first);

        assert!(!jobs.is_running());
        assert!(jobs.start().is_ok());
    }

    #[test]
    fn cancel_reaches_the_running_job() {
        let jobs = Jobs::default();
        assert!(!jobs.cancel(), "nothing to cancel");
        let guard = jobs.start().unwrap();

        assert!(jobs.cancel());

        assert!(guard.cancel.is_cancelled());
    }

    #[test]
    fn a_new_job_starts_uncancelled_after_a_cancelled_one() {
        let jobs = Jobs::default();
        let first = jobs.start().unwrap();
        jobs.cancel();
        drop(first);

        assert!(!jobs.start().unwrap().cancel.is_cancelled());
    }
}
