//! One result delivered to the event loop. No UI code waits on a thread or a
//! future.

use eframe::egui;
use std::{future::Future, sync::mpsc, time::Duration};

pub struct Pending<T>(mpsc::Receiver<T>);

impl<T: Send + 'static> Pending<T> {
    pub fn start(
        ctx: &egui::Context,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        // A stalled filesystem must not hold up the async runtime at shutdown.
        if let Err(error) = std::thread::Builder::new()
            .name("desktop task".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            })
        {
            crate::diagnostics::record("desktop worker", error.kind());
        }
        Self(rx)
    }

    pub fn from_future(
        ctx: &egui::Context,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _ = tx.send(work.await);
            ctx.request_repaint();
        });
        Self(rx)
    }

    /// A disconnected sender is a finished, failed job, never a perpetual
    /// spinner.
    pub fn poll(&self, ctx: &egui::Context) -> Option<Result<T, &'static str>> {
        match self.0.try_recv() {
            Ok(value) => Some(Ok(value)),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("The background task stopped. Try again."))
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_or_disconnected_worker_never_blocks_the_next_frame() {
        let ctx = egui::Context::default();
        let (send, receive) = mpsc::channel();
        let pending =
            Pending::<u32>::start(&ctx, move || receive.recv().unwrap());
        assert_eq!(pending.poll(&ctx), None);
        send.send(42).unwrap();
        assert_eq!(pending.0.recv_timeout(Duration::from_secs(5)).unwrap(), 42);
        let (send, receive) = mpsc::channel::<u32>();
        drop(send);
        assert!(Pending(receive).poll(&ctx).unwrap().is_err());
    }
}
