use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

use golden_io::WorkerNotifier;
use golden_video::web::{Command, Connection};
use uuid::Uuid;

pub(crate) struct Frames {
    sender: SyncSender<Command>,
    receiver: Receiver<Command>,
    pending: RefCell<Option<Command>>,
    overflow: Arc<AtomicBool>,
    wake: WorkerNotifier,
}

impl Frames {
    pub fn new(wake: WorkerNotifier) -> Self {
        // Two export slots per page, with room for overlap while pages retire.
        let (sender, receiver) = sync_channel(4 * super::super::MAX_PAGES);
        Self {
            sender,
            receiver,
            pending: RefCell::default(),
            overflow: Arc::default(),
            wake,
        }
    }

    pub fn reset(&mut self, wake: WorkerNotifier) {
        *self = Self::new(wake);
    }

    pub fn release(&self, page: Uuid, sequence: u64) -> impl FnOnce() + Send + Sync + 'static {
        let sender = self.sender.clone();
        let overflow = self.overflow.clone();
        let wake = self.wake.clone();
        move || {
            if matches!(
                sender.try_send(Command::ReleaseFrame { page, sequence }),
                Err(TrySendError::Full(_))
            ) {
                overflow.store(true, Ordering::Release);
            }
            wake.notify();
        }
    }

    pub fn flush(&self, pipe: &Connection) -> Result<(), ()> {
        if self.overflow.load(Ordering::Acquire) {
            return Err(());
        }
        let delayed = self.pending.borrow_mut().take();
        for command in delayed.into_iter().chain(self.receiver.try_iter()) {
            match pipe.send(command) {
                Ok(()) => {}
                Err(TrySendError::Full(command)) => {
                    *self.pending.borrow_mut() = Some(command);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => return Err(()),
            }
        }
        Ok(())
    }
}
