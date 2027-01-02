//! Wake the window when a worker publishes a change.

use super::*;
use tokio::sync::watch;

// A nonzero delay asks egui for one pass. Changes arriving together share
// its earliest deadline, even when several transfers update at once.
const BATCH: Duration = Duration::from_millis(40);

/// Watch the original receiver's version, including changes made before
/// the task starts. A final unseen value is delivered before channel close.
pub(super) fn on_change<T: Send + Sync + 'static>(
    ctx: &egui::Context,
    mut changes: watch::Receiver<T>,
) {
    let ctx = ctx.clone();
    // Only the producer owns a sender. Shutting it down ends this task.
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            ctx.request_repaint_after(BATCH);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{transfer::Review, window::tests::client};
    use tokio::{sync::mpsc, time::timeout};

    fn settled_delay(c: &mut Client) -> Duration {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut delay = Duration::ZERO;
        // Allow focus, layout and scrollbar changes to settle.
        for second in 0..8 {
            let input = egui::RawInput {
                time: Some(f64::from(second)),
                ..Default::default()
            };
            let frame = ctx.run_ui(input, |ui| c.window(ui));
            delay =
                frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            frame.drop_without_applying_deltas();
        }
        delay
    }

    #[tokio::test]
    async fn static_downloads_and_reviews_do_not_schedule_frames() {
        let mut c = client(None, &[]);
        c.page = Page::List;
        assert_eq!(settled_delay(&mut c), Duration::MAX);
        for phase in [Phase::Paused, Phase::Active, Phase::Complete] {
            c.items = vec![Item::fake(1, phase, false)];
            for page in [Page::List, Page::Item(1)] {
                c.page = page;
                assert_eq!(settled_delay(&mut c), Duration::MAX, "{phase:?}");
            }
        }
        c.items = vec![Item::fake(1, Phase::Review, false)];
        let task = c.items[0].task.as_mut().unwrap();
        let mut snapshot = task.progress.borrow().clone();
        snapshot.review = Some(Arc::new(Review::default()));
        task.progress = watch::channel(snapshot).1;
        assert_eq!(settled_delay(&mut c), Duration::MAX);
    }

    #[tokio::test]
    async fn only_visible_elapsed_seconds_need_a_clock() {
        let mut c = client(None, &[]);
        c.items.push(Item::fake(1, Phase::Finding, false));
        c.page = Page::List;
        assert_eq!(settled_delay(&mut c), Duration::MAX);
        c.page = Page::Item(1);
        let delay = settled_delay(&mut c);
        assert!(delay > Duration::ZERO && delay <= Duration::from_secs(1));
    }

    fn listen(ctx: &egui::Context) -> mpsc::UnboundedReceiver<Duration> {
        let (send, receive) = mpsc::unbounded_channel();
        ctx.set_request_repaint_callback(move |request| {
            let _ = send.send(request.delay);
        });
        receive
    }

    #[tokio::test]
    async fn a_burst_including_a_closed_channel_gets_one_deadline() {
        let ctx = egui::Context::default();
        let mut wakes = listen(&ctx);
        // The first transfer completed before the window subscribed.
        let (tx, rx) = watch::channel(0);
        tx.send_replace(1);
        drop(tx);
        on_change(&ctx, rx);
        let next = timeout(Duration::from_secs(3), wakes.recv());
        assert_eq!(next.await.unwrap(), Some(BATCH));
        let (tx, rx) = watch::channel(0);
        on_change(&ctx, rx);
        tx.send_replace(1);
        tx.send_replace(2);
        drop(tx);
        // Only the two listeners and this test hold the context.
        drop(ctx);
        let next = timeout(Duration::from_secs(3), wakes.recv());
        assert_eq!(next.await.unwrap(), None);
    }

    #[tokio::test]
    async fn network_change_and_early_failure_wake_a_quiet_window() {
        let ctx = egui::Context::default();
        let mut wakes = listen(&ctx);
        let mut c = client(None, &[]);
        on_change(&ctx, c.engine.network());
        c.engine.choose(Choice::Adapter("absent".into()));
        let next = timeout(Duration::from_secs(3), wakes.recv());
        assert_eq!(next.await.unwrap(), Some(BATCH));
        c.source = "invalid extension.txt".into();
        let ctx = egui::Context::default();
        let mut wakes = listen(&ctx);
        c.add(&ctx);
        let next = timeout(Duration::from_secs(3), wakes.recv());
        assert_eq!(next.await.unwrap(), Some(BATCH));
        assert_eq!(c.items[0].progress().phase(), Phase::Failed);
    }
}
