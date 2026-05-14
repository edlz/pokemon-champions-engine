//! Transport-agnostic search telemetry. Use `NoopSearchTelemetry` on hot paths.

use serde::{Deserialize, Serialize};

use crate::action_codec::ActionKey;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchStarted {
    pub root_side: usize,
    pub max_iterations: Option<u32>,
    pub max_time_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RootActionStats {
    pub action_key: ActionKey,
    pub visits: u32,
    pub total_value: f32,
    pub mean_value: f32,
    pub visit_share: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchSummary {
    pub iterations: u32,
    pub elapsed_ms: u64,
    pub max_depth: u16,
    pub nodes_expanded: u32,
    pub root_actions: Vec<RootActionStats>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IterationBatch {
    pub summary: SearchSummary,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchFinished {
    pub summary: SearchSummary,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SearchEvent {
    Started(SearchStarted),
    IterationBatch(IterationBatch),
    Finished(SearchFinished),
}

pub trait SearchTelemetry {
    fn on_search_started(&mut self, _event: &SearchStarted) {}
    fn on_iteration_batch(&mut self, _event: &IterationBatch) {}
    fn on_search_finished(&mut self, _event: &SearchFinished) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSearchTelemetry;

impl SearchTelemetry for NoopSearchTelemetry {}

#[derive(Clone, Debug, Default)]
pub struct RecordingSearchTelemetry {
    pub events: Vec<SearchEvent>,
}

impl RecordingSearchTelemetry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}

impl SearchTelemetry for RecordingSearchTelemetry {
    fn on_search_started(&mut self, event: &SearchStarted) {
        self.events.push(SearchEvent::Started(event.clone()));
    }

    fn on_iteration_batch(&mut self, event: &IterationBatch) {
        self.events.push(SearchEvent::IterationBatch(event.clone()));
    }

    fn on_search_finished(&mut self, event: &SearchFinished) {
        self.events.push(SearchEvent::Finished(event.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_telemetry_captures_batched_events() {
        let started = SearchStarted {
            root_side: 0,
            max_iterations: Some(100),
            max_time_ms: None,
        };
        let batch = IterationBatch {
            summary: SearchSummary {
                iterations: 50,
                elapsed_ms: 10,
                ..Default::default()
            },
        };
        let finished = SearchFinished {
            summary: SearchSummary {
                iterations: 100,
                elapsed_ms: 20,
                ..Default::default()
            },
        };

        let mut telemetry = RecordingSearchTelemetry::new();
        telemetry.on_search_started(&started);
        telemetry.on_iteration_batch(&batch);
        telemetry.on_search_finished(&finished);

        assert_eq!(telemetry.events.len(), 3);
        assert!(matches!(telemetry.events[0], SearchEvent::Started(_)));
        assert!(matches!(
            telemetry.events[1],
            SearchEvent::IterationBatch(_)
        ));
        assert!(matches!(telemetry.events[2], SearchEvent::Finished(_)));
    }
}
