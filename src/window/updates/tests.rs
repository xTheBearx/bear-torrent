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
    Stage::Working(Work {
        version: Version::current(),
        progress: Arc::new(Progress {
            installing: installing.into(),
            ..Default::default()
        }),
        job: Pending::from_future(&ctx, std::future::pending()),
        _keep: oneshot::channel().0,
    })
}

#[tokio::test]
async fn every_stage_can_be_shown() {
    let ctx = egui::Context::default();
    let never = Pending::from_future(&ctx, std::future::pending());
    for stage in [
        Stage::Looking(never),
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
