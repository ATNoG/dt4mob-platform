use tokio::sync::mpsc;

use crate::metrics::{BATCH_CHANNEL_FULL_DROPPED, BATCH_EVENTS_SENT};
use crate::models::ditto_event::DittoEvent;

pub struct DittoEventsManager {
    sender: mpsc::Sender<DittoEvent>,
}

impl DittoEventsManager {
    pub fn new(sender: mpsc::Sender<DittoEvent>) -> Self {
        Self { sender }
    }

    pub fn try_write(&self, event: DittoEvent) -> Result<(), mpsc::error::TrySendError<DittoEvent>> {
        let result = self.sender.try_send(event);
        if result.is_ok() {
            BATCH_EVENTS_SENT.inc();
        } else if let Err(mpsc::error::TrySendError::Full(_)) = &result {
            BATCH_CHANNEL_FULL_DROPPED.inc();
        }
        result
    }
}
