//! Emails dragged straight from a mail app, which has no file on disk to offer.
//! The drop is dispatched before the message arrives, so navigation during
//! delivery cannot change the destination.
use crate::{board::Board, domain::Email};
use async_channel::{Receiver, Sender};
use gpui_kit::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::install;
#[cfg(target_os = "windows")]
pub use windows::install;

type Message = Result<Email, &'static str>;
pub type Delivery = Receiver<Message>;
type Events = Sender<(FileDropEvent, Option<Delivery>)>;

fn listen(window: &Window, cx: &App, board: WeakEntity<Board>) -> Events {
    let (tx, rx): (Events, _) = async_channel::unbounded();
    window
        .spawn(cx, async move |cx| {
            while let Ok((event, delivery)) = rx.recv().await {
                if cx
                    .update(|window, cx| {
                        let submitting = delivery.is_some();
                        if submitting {
                            let _ = board.update(cx, |b, _| b.promised_email = delivery);
                        }
                        window.dispatch_event(PlatformInput::FileDrop(event), cx);
                        if submitting {
                            let _ = board.update(cx, |b, _| b.promised_email = None);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    tx
}

/// Dispatches the drop. The message goes into the returned channel.
fn submit(events: &Events, position: Point<Pixels>) -> Option<Sender<Message>> {
    let (sender, delivery) = async_channel::bounded(1);
    events
        .try_send((FileDropEvent::Submit { position }, Some(delivery)))
        .ok()?;
    Some(sender)
}
