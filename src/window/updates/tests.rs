//! Every stage of the dialog, without a connection.

use super::*;
use crate::update::{test_release, test_step};
use crate::window::tests::{client, draw};

fn updates(stage: Stage) -> Updates {
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    Updates {
        engine,
        folder: PathBuf::new(),
        stage,
    }
}

fn working(installing: bool) -> Stage {
    let ctx = egui::Context::default();
    let progress = Arc::new(Progress::default());
    if installing {
        progress.begin_install().unwrap();
    }
    Stage::Working(Work {
        version: Version::current(),
        progress,
        job: Pending::from_future(&ctx, std::future::pending()),
        _keep: oneshot::channel().0,
    })
}

#[tokio::test]
async fn every_stage_can_be_shown() {
    let ctx = egui::Context::default();
    let never = Pending::from_future(&ctx, std::future::pending());
    for stage in [
        Stage::Looking(Lookup {
            job: never,
            _keep: oneshot::channel().0,
        }),
        Stage::Latest,
        Stage::Found(test_release()),
        Stage::Found(Release {
            package: None,
            ..test_release()
        }),
        working(false),
        working(true),
        Stage::Done(Version::current(), Step::Drag),
        Stage::Failed("No.".into()),
    ] {
        let mut c = client(None, &[]);
        c.dialog = Dialog::Updates(Box::new(updates(stage)));
        draw(&mut c);
        assert!(matches!(c.dialog, Dialog::Updates(_)));
    }
}

#[tokio::test]
async fn cancel_ends_a_download_but_not_an_installation() {
    let button = |stage: &Stage| stage.text().2[0];
    assert_eq!(button(&working(false)), ("Cancel", true));
    assert_eq!(button(&working(true)), ("Cancel", false));
    let (keep, cancel) = oneshot::channel();
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    let progress = Arc::new(Progress::default());
    drop(keep);
    let job = Job {
        network: engine.network(),
        release: test_release(),
        folder: "never made".into(),
        progress,
    };
    assert_eq!(job.run(cancel).await.unwrap_err().to_string(), "Cancelled.");
}

#[tokio::test]
async fn keeping_the_window_open_forgets_the_restart() {
    let ctx = egui::Context::default();
    let mut c = client(None, &[]);
    let step = test_step();
    let mut dialog = updates(Stage::Done(Version::current(), step));
    let wish = dialog.choose(0, &ctx);
    assert!(wish.close);
    c.hand_over(wish.successor.unwrap(), &ctx);
    assert!(c.may_close());
    c.keep_open();
    assert_eq!(c.closing, Closing::No);
}

#[tokio::test]
async fn verification_precedes_installation_and_failure_never_offers_install() {
    let ctx = egui::Context::default();
    let mut dialog = updates(working(false));
    let Stage::Working(work) = &dialog.stage else {
        unreachable!()
    };
    work.progress.total.store(40, Ordering::Relaxed);
    assert!(working_text(work).0.contains("Downloading"));
    work.progress.done.store(40, Ordering::Relaxed);
    assert!(working_text(work).0.contains("Verifying"));
    assert_eq!(working_text(work).2[0], ("Cancel", true));
    work.progress.begin_install().unwrap();
    assert!(working_text(work).1.contains("verified"));
    assert!(!dialog.choose(0, &ctx).close);

    let failure = Stage::Failed("Invalid signature.".into());
    let (title, _, actions) = failure.text();
    assert!(title.contains("Invalid signature."));
    assert_eq!(actions, [("Try again", true), ("Close", true)]);
}

#[tokio::test]
async fn manual_updates_offer_notes_and_cancel_without_installing() {
    let ctx = egui::Context::default();
    let mut release = test_release();
    assert!(found_text(&release).1.contains("signature verified"));
    assert_eq!(found_text(&release).2[1], ("Release notes", true));
    release.package = None;
    let mut dialog = updates(Stage::Found(release));
    assert_eq!(dialog.stage.text().2[0], ("Release notes", true));
    let wish = dialog.choose(1, &ctx);
    assert!(wish.close && wish.successor.is_none());
}

#[tokio::test]
async fn failed_vpn_check_preserves_active_and_paused_transfers() {
    let ctx = egui::Context::default();
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path().into()).unwrap();
    let mut c = client(Some(store), &[]);
    c.items = vec![
        Item::fake(1, Phase::Active, false),
        Item::fake(2, Phase::Paused, false),
    ];
    c.choice = Choice::Adapter("Unavailable test adapter".into());
    c.engine.choose(c.choice.clone());
    let mut dialog = Updates::new(c.engine.clone(), tmp.path().into(), &ctx);
    tokio::time::timeout(Duration::from_secs(5), async {
        while matches!(dialog.stage, Stage::Looking(_)) {
            tokio::task::yield_now().await;
            dialog.poll(&ctx);
        }
    })
    .await
    .unwrap();
    assert!(
        matches!(&dialog.stage, Stage::Failed(s) if s.contains("not connected"))
    );
    assert_eq!(*c.engine.network().borrow(), c.choice.pending());
    c.update(true);
    let items = c.store.as_ref().unwrap().load();
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().filter(|i| i.should_go_on()).count(), 1);
}

#[tokio::test]
async fn cancelling_during_final_sync_prevents_installation() {
    let ctx = egui::Context::default();
    let mut dialog = updates(working(false));
    let Stage::Working(work) = &dialog.stage else {
        unreachable!()
    };
    let progress = work.progress.clone();
    progress.total.store(40, Ordering::Relaxed);
    progress.done.store(40, Ordering::Relaxed);
    assert!(dialog.choose(0, &ctx).close);
    assert!(progress.begin_install().is_err());
    assert!(!progress.installing());
}
