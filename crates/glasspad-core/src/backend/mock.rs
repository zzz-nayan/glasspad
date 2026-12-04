use std::sync::{Arc, Mutex};
use crate::backend::{BackendCapabilities, BackendError, ControllerBackend, TargetKind};
use crate::input::CanonicalState;

/// In-memory virtual controller backend for headless tests and non-driver dev environments.
#[derive(Debug, Clone)]
pub struct MockBackend {
    kind: TargetKind,
    history: Arc<Mutex<Vec<CanonicalState>>>,
    unplugged: Arc<Mutex<bool>>,
}

impl MockBackend {
    pub fn new(kind: TargetKind) -> Self {
        Self {
            kind,
            history: Arc::new(Mutex::new(Vec::new())),
            unplugged: Arc::new(Mutex::new(false)),
        }
    }

    pub fn history(&self) -> Vec<CanonicalState> {
        self.history.lock().map(|h| h.clone()).unwrap_or_default()
    }

    pub fn last_state(&self) -> Option<CanonicalState> {
        self.history.lock().ok().and_then(|h| h.last().copied())
    }

    pub fn is_unplugged(&self) -> bool {
        self.unplugged.lock().map(|u| *u).unwrap_or(false)
    }
}

impl ControllerBackend for MockBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            target: self.kind,
            supports_rumble: true,
            supports_analog_triggers: true,
            supports_imu: true,
        }
    }

    fn submit(&mut self, state: &CanonicalState) -> Result<(), BackendError> {
        if let Ok(mut h) = self.history.lock() {
            h.push(*state);
        }
        Ok(())
    }

    fn unplug(&mut self) -> Result<(), BackendError> {
        if let Ok(mut u) = self.unplugged.lock() {
            *u = true;
        }
        Ok(())
    }
}
