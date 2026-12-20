use super::*;

type CaptureKey = (Page, Horizon, Option<NaiveDate>, Option<i64>);

#[derive(Default)]
pub(super) struct CaptureDrafts {
    active: Option<CaptureKey>,
    pending: std::collections::HashMap<CaptureKey, String>,
    pub(super) saved: Option<String>,
}

impl CaptureDrafts {
    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    // A save can finish after the user has started typing the next task.
    // Only clear text that still matches the completed capture.
    fn switch(&mut self, target: Option<CaptureKey>, text: &str) -> Option<String> {
        let clear = self.saved.take().is_some_and(|saved| text.trim() == saved);
        if self.active == target {
            return clear.then(String::new);
        }
        if let Some(old) = self.active
            && !clear
            && !text.is_empty()
        {
            self.pending.insert(old, text.to_owned());
        }
        self.active = target;
        Some(
            target
                .and_then(|key| self.pending.remove(&key))
                .unwrap_or_default(),
        )
    }
}

impl Board {
    pub(super) fn sync_capture(
        &mut self,
        day: NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = match self.page {
            Page::Project(id) => Some((self.page, Horizon::Inbox, None, self.active_column(id))),
            Page::Inbox => Some((self.page, Horizon::Inbox, None, None)),
            Page::Today => Some((self.page, Horizon::Today, Some(day), None)),
            page => self
                .inline
                .filter(|(active, _)| *active == page)
                .map(|(_, place)| (page, place.lane, place.lane.start(place.date), None)),
        };
        if self.drafts.active == target && self.drafts.saved.is_none() {
            return;
        }
        let text = self.capture.read(cx).value();
        if let Some(draft) = self.drafts.switch(target, &text) {
            self.capture
                .update(cx, |field, cx| field.set_value(draft, window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn switching_destinations_preserves_only_unsaved_text() {
        let inbox = Some((Page::Inbox, Horizon::Inbox, None, None));
        let project = Some((Page::Project(1), Horizon::Inbox, None, Some(2)));
        let mut drafts = CaptureDrafts::default();
        drafts.switch(inbox, "");
        drafts.saved = Some("First".into());
        assert_eq!(drafts.switch(project, "Second").as_deref(), Some(""));
        drafts.saved = Some("Project task".into());
        assert_eq!(
            drafts.switch(inbox, " Project task ").as_deref(),
            Some("Second")
        );
        assert_eq!(drafts.switch(project, "").as_deref(), Some(""));
    }
}
