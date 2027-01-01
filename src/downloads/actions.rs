//! Selection-wide commands. Eligibility is independent of how rows are drawn.

use crate::{
    list::Item,
    transfer::{Phase, Progress},
};

/// What the user wants to do with some of the downloads.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Show,
    Pause,
    Resume,
    Remove,
    OpenFolder,
}

pub fn can_pause(p: &Progress) -> bool {
    p.phase() == Phase::Active && p.pausable()
}

/// What can be done now with these downloads, and else why not.
pub struct Offers {
    /// Pause, resume or try again.
    pub run: (Ask, &'static str, Result<(), &'static str>),
    pub any: Result<(), &'static str>,
}

#[derive(Default)]
struct Selection {
    any: bool,
    active: bool,
    resume: bool,
    failed: bool,
}

impl Offers {
    pub fn new<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        // Prefer a pause if at least one running download can pause. Do not
        // retain complete progress snapshots for a large selection.
        let mut phases = Selection::default();
        for item in items {
            phases.any = true;
            let progress = item.progress();
            if can_pause(&progress) {
                return Self {
                    run: (Ask::Pause, "Pause", Ok(())),
                    any: Ok(()),
                };
            }
            match progress.phase() {
                Phase::Active => phases.active = true,
                Phase::Paused | Phase::Stopped => phases.resume = true,
                Phase::Failed => phases.failed = true,
                Phase::Complete | Phase::Finding | Phase::Review => {}
            }
        }
        Self::from_phases(phases)
    }

    fn from_phases(phases: Selection) -> Self {
        let run = if phases.active {
            (
                Ask::Pause,
                "Pause",
                Err("No selected download is ready to pause."),
            )
        } else if phases.resume {
            (Ask::Resume, "Resume", Ok(()))
        } else if phases.failed {
            (Ask::Resume, "Try again", Ok(()))
        } else if !phases.any {
            (Ask::Pause, "Pause", Err("Select a download first."))
        } else {
            (Ask::Pause, "Pause", Err("There is nothing to pause."))
        };
        Self {
            run,
            any: phases.any.then_some(()).ok_or("Select a download first."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_fit_what_is_selected() {
        let offer = |phases: &[Phase]| {
            let items: Vec<_> =
                phases.iter().map(|p| Item::fake(1, *p, false)).collect();
            let offers = Offers::new(items.iter());
            (offers.run.0, offers.run.1, offers.any.is_ok())
        };
        use Phase::*;
        assert_eq!(offer(&[]), (Ask::Pause, "Pause", false));
        assert_eq!(offer(&[Stopped, Active]), (Ask::Pause, "Pause", true));
        assert_eq!(offer(&[Failed, Paused]), (Ask::Resume, "Resume", true));
        assert_eq!(
            offer(&[Complete, Failed]),
            (Ask::Resume, "Try again", true)
        );
    }

    #[test]
    fn offers_do_not_depend_on_the_order_of_a_mixed_selection() {
        let mut items = [
            Item::fake(1, Phase::Failed, false),
            Item::fake(2, Phase::Paused, false),
            Item::fake(3, Phase::Active, false),
        ];
        let first = Offers::new(items.iter());
        assert_eq!(first.run, (Ask::Pause, "Pause", Ok(())));
        items.reverse();
        assert_eq!(first.run, Offers::new(items.iter()).run);
        assert_eq!(
            Offers::new(items[1..].iter()).run,
            (Ask::Resume, "Resume", Ok(()))
        );
        assert!(Offers::new(items[..0].iter()).run.2.is_err());
    }
}
