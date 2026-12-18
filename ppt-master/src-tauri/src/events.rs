//! Messages sent to the window while a long job (installation, building a deck) runs.

use std::sync::Arc;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    /// A step starts.
    Stage,
    /// Percentage of the current step (only when it is known).
    Progress,
    /// One line of text from a program, for the details panel.
    Log,
    StageDone,
    Done,
    Failed,
    /// Running total of what an AI job has used and costs.
    Usage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobEvent {
    /// "install" or "sample".
    pub job: String,
    pub kind: EventKind,
    pub stage: String,
    pub message: String,
    pub percent: Option<u8>,
}

pub type Reporter = Arc<dyn Fn(JobEvent) + Send + Sync>;

/// Helper to build events for one job.
#[derive(Clone)]
pub struct Emitter {
    job: &'static str,
    report: Reporter,
}

impl Emitter {
    pub fn new(job: &'static str, report: Reporter) -> Emitter {
        Emitter { job, report }
    }

    fn send(&self, kind: EventKind, stage: &str, message: &str, percent: Option<u8>) {
        (self.report)(JobEvent {
            job: self.job.to_string(),
            kind,
            stage: stage.to_string(),
            message: message.to_string(),
            percent,
        });
    }

    pub fn stage(&self, stage: &str, message: &str) {
        self.send(EventKind::Stage, stage, message, None);
    }

    pub fn progress(&self, stage: &str, percent: u8) {
        self.send(EventKind::Progress, stage, "", Some(percent.min(100)));
    }

    pub fn log(&self, stage: &str, line: &str) {
        self.send(EventKind::Log, stage, line, None);
    }

    pub fn usage(&self, summary: &str) {
        self.send(EventKind::Usage, "", summary, None);
    }

    pub fn stage_done(&self, stage: &str) {
        self.send(EventKind::StageDone, stage, "", Some(100));
    }

    pub fn done(&self, message: &str) {
        self.send(EventKind::Done, "", message, Some(100));
    }

    pub fn failed(&self, stage: &str, message: &str) {
        self.send(EventKind::Failed, stage, message, None);
    }
}

/// Turns "bytes so far / total" into a percentage that is only reported when it changes.
pub struct PercentTracker {
    last: Option<u8>,
}

impl PercentTracker {
    pub fn new() -> PercentTracker {
        PercentTracker { last: None }
    }

    /// `Some(percent)` when the whole percentage differs from the last one returned.
    pub fn update(&mut self, done: u64, total: Option<u64>) -> Option<u8> {
        let total = total.filter(|t| *t > 0)?;
        let percent = ((done.min(total) * 100) / total) as u8;
        if self.last == Some(percent) {
            return None;
        }
        self.last = Some(percent);
        Some(percent)
    }
}

impl Default for PercentTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn reports_a_percentage_only_when_it_changes() {
        let mut tracker = PercentTracker::new();

        assert_eq!(tracker.update(0, Some(200)), Some(0));
        assert_eq!(tracker.update(1, Some(200)), None);
        assert_eq!(tracker.update(2, Some(200)), Some(1));
        assert_eq!(tracker.update(200, Some(200)), Some(100));
        assert_eq!(tracker.update(999, Some(200)), None);
    }

    #[test]
    fn has_no_percentage_when_the_size_is_unknown() {
        let mut tracker = PercentTracker::new();

        assert_eq!(tracker.update(50, None), None);
        assert_eq!(tracker.update(50, Some(0)), None);
    }

    #[test]
    fn emitter_tags_every_event_with_its_job() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let emitter = Emitter::new("install", Arc::new(move |e| sink.lock().unwrap().push(e)));

        emitter.stage("uv", "Téléchargement");
        emitter.progress("uv", 250);
        emitter.done("Terminé");

        let events = seen.lock().unwrap();
        assert!(events.iter().all(|e| e.job == "install"));
        assert_eq!(events[1].percent, Some(100), "percent is capped at 100");
        assert_eq!(events[2].kind, EventKind::Done);
    }

    #[test]
    fn serialises_with_camel_case_names_for_the_window() {
        let event = JobEvent {
            job: "install".into(),
            kind: EventKind::StageDone,
            stage: "uv".into(),
            message: String::new(),
            percent: Some(100),
        };

        let json = serde_json::to_string(&event).unwrap();

        assert!(json.contains("\"kind\":\"stageDone\""), "{json}");
    }
}
