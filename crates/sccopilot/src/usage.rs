//! What the computer with the game uses (processor, memory, graphics card), asked of ScMon
//! (`/system/usage`) only while something on the screen shows it, apart from the stream: a ScMon
//! that does not know it yet serves everything else.

use std::cell::Cell;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use scmon_client::{Client, Error};
use scmon_model::SystemUsage;

/// As often as ScMon reads it.
const EVERY: Duration = Duration::from_secs(2);
/// An older ScMon, or no right to read it: asked again after this.
const REFUSED: Duration = Duration::from_secs(60);
/// Drawn so long ago: nobody looks.
const SHOWN: Duration = Duration::from_secs(5);
/// A value this old is none.
const STALE: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct PcUsage {
    now: Option<(Instant, SystemUsage)>,
    rx: Option<Receiver<Result<SystemUsage, Error>>>,
    next: Option<Instant>,
    /// Something that shows it was last drawn then.
    shown: Cell<Option<Instant>>,
}

impl PcUsage {
    /// Called by whatever draws one of its values.
    pub fn show(&self) {
        self.shown.set(Some(Instant::now()));
    }

    pub fn now(&self) -> Option<&SystemUsage> {
        let (at, u) = self.now.as_ref()?;
        (at.elapsed() < STALE).then_some(u)
    }

    /// Every frame: asks again when it is time and somebody looks.
    pub fn poll(&mut self, client: &Client, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok(u)) => self.now = Some((Instant::now(), u)),
                Ok(Err(Error::Api { .. })) => self.next = Some(Instant::now() + REFUSED),
                Ok(Err(_)) | Err(_) => {}
            }
            self.rx = None;
        }
        if self.shown.get().is_none_or(|t| t.elapsed() > SHOWN) {
            return;
        }
        // Also while nothing else makes a frame.
        ctx.request_repaint_after(EVERY);
        if self.next.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.next = Some(Instant::now() + EVERY);
        let (tx, rx) = mpsc::channel();
        let (client, ctx) = (client.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(client.get("system/usage"));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_while_it_is_shown() {
        let (client, ctx) = (
            Client::new("http://127.0.0.1:9", None, None),
            egui::Context::default(),
        );
        let mut u = PcUsage::default();
        u.poll(&client, &ctx);
        assert!(u.rx.is_none());
        u.show();
        u.poll(&client, &ctx);
        assert!(u.rx.is_some() && u.now().is_none());
        // What it said some time ago is no value.
        u.now = Some((Instant::now(), SystemUsage::default()));
        assert!(u.now().is_some());
        u.now = Instant::now()
            .checked_sub(STALE)
            .map(|t| (t, SystemUsage::default()));
        assert!(u.now().is_none());
    }
}
