use super::*;

impl Board {
    pub(crate) fn can_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy() && self.operations.recovery().is_none() {
            self.error = Some("Please wait for saving to finish, then quit again.".into());
            cx.notify();
            return false;
        }
        if self.operations.recovery().is_none()
            && !self.flush_before(cx, |b, _, cx| {
                if b.can_quit(cx) {
                    cx.quit();
                }
            })
        {
            return false;
        }
        if self.operations.recovery().is_none() && self.draft_count(cx) > 0 {
            self.review_drafts(drafts::Review::Quit, cx);
            return false;
        }
        // Do not start a queued write after the window has agreed to quit.
        self.ipc_listener = None;
        true
    }
}
