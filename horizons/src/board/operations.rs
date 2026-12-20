use super::{Board, flush::Continuation, settings::Recovery};

#[derive(Default)]
pub(super) struct Operations {
    running: bool,
    recovery: Option<Recovery>,
    refresh_epoch: u64,
    pub(super) backing_up: bool,
    pub(super) continuation: Option<Continuation>,
}

impl Board {
    pub(super) fn busy(&self) -> bool {
        self.operations.busy()
    }
}

impl Operations {
    // A durable write with a failed reload blocks editing even between retries.
    fn busy(&self) -> bool {
        self.running || self.recovery.is_some()
    }

    pub(super) fn start(&mut self) {
        self.running = true;
    }

    pub(super) fn finish(&mut self) {
        self.running = false;
    }

    pub(super) fn recovery(&self) -> Option<Recovery> {
        self.recovery
    }

    pub(super) fn can_retry(&self) -> bool {
        self.recovery.is_some() && !self.running
    }

    pub(super) fn start_refresh(&mut self) -> u64 {
        self.refresh_epoch += 1;
        self.refresh_epoch
    }

    pub(super) fn current_refresh(&self, epoch: u64) -> bool {
        self.refresh_epoch == epoch
    }

    pub(super) fn require_reload(&mut self, reason: Recovery) {
        // Discard queued work and invalidate profiles read before replacement.
        *self = Self {
            recovery: Some(reason),
            refresh_epoch: self.refresh_epoch + 1,
            ..Self::default()
        };
    }

    pub(super) fn reloaded(&mut self) {
        self.recovery = None;
    }
}

#[test]
fn failed_refresh_blocks_writes_until_a_successful_reload() {
    let mut ops = Operations::default();
    let previous = ops.start_refresh();
    ops.start();
    ops.require_reload(Recovery::External);
    ops.finish();
    assert!(!ops.current_refresh(previous));
    assert!(ops.busy() && ops.can_retry());
    ops.start();
    assert!(ops.busy() && !ops.can_retry());
    ops.finish();
    assert!(ops.busy() && ops.can_retry());
    ops.reloaded();
    assert!(!ops.busy() && !ops.can_retry());
}
