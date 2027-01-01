//! The commands of the add page, the review and the order of the list.

use super::{view::review_block, *};
use crate::downloads::Column;

impl Client {
    /// The review that is shown, if one is, with whether it can begin.
    fn review(&self) -> Option<Result<bool, &'static str>> {
        let Page::Item(id) = self.page else {
            return None;
        };
        let item = self.items.iter().find(|item| item.id == id)?;
        let p = item.progress();
        let plan = p.review.as_ref().filter(|_| p.phase() == Phase::Review)?;
        let choice = plan.choice(&item.skipped);
        Some(match review_block(&choice, plan.most, item.overwrite) {
            None => Ok(choice.existing > 0),
            Some(why) => Err(why),
        })
    }

    /// The words of the command that starts what was reviewed.
    pub(super) fn begin_name(&self) -> &'static str {
        match self.review() {
            Some(Ok(true)) => "Resume download",
            _ => "Start download",
        }
    }

    fn before_start(&self) -> bool {
        let Page::Item(id) = self.page else {
            return false;
        };
        self.items.iter().any(|item| {
            item.id == id
                && matches!(
                    item.progress().phase(),
                    Phase::Finding | Phase::Review
                )
        })
    }

    fn can_review(&self) -> Result<(), &'static str> {
        if self.page == Page::Add && !self.source.trim().is_empty() {
            Ok(())
        } else {
            Err("Enter a magnet link or choose a file first.")
        }
    }

    pub(super) fn can_form(
        &self,
        command: Command,
    ) -> Result<(), &'static str> {
        let adding = self.page == Page::Add;
        match command {
            Command::Review => self.can_review(),
            Command::Begin => match self.review() {
                Some(Ok(_)) => Ok(()),
                Some(Err(why)) => Err(why),
                None => Err("There is no review to start from."),
            },
            Command::CancelReview if !self.before_start() => {
                Err("No download is waiting to start.")
            }
            Command::Skip if !adding || self.waiting.is_empty() => {
                Err("No other link is waiting.")
            }
            Command::Sort(_) if self.page != Page::List => {
                Err("Show the downloads first.")
            }
            _ => Ok(()),
        }
    }

    fn begin_download(&mut self) {
        let Page::Item(id) = self.page else { return };
        let Some(item) = self.item(id) else { return };
        if let Some(task) = &item.task {
            let _ = task.commands.send(Action::Begin(item.skipped.clone()));
        }
        self.page = Page::List;
        self.next_link();
    }

    /// Back to the form, for example to choose another folder.
    fn cancel_review(&mut self) {
        let Page::Item(id) = self.page else { return };
        let Some(input) = self.item(id).map(|item| item.job.input.clone())
        else {
            return;
        };
        self.remove(id);
        self.source = input;
        self.page = Page::Add;
    }

    pub(super) fn run_form(&mut self, command: Command, ctx: &egui::Context) {
        match command {
            Command::Review => self.add(ctx),
            Command::Begin => self.begin_download(),
            Command::CancelReview => self.cancel_review(),
            Command::Skip => self.next_link(),
            Command::ChooseFolder => {
                self.page = Page::Add;
                self.pick(ctx, Pick::Folder);
            }
            Command::Sort(column) => self.table.sort_by(column),
            _ => {}
        }
    }

    /// The order of the list, in the View menu.
    pub(super) fn sort_rows(
        &self,
        ui: &mut egui::Ui,
        row: &mut dyn FnMut(&mut egui::Ui, Command, &str, bool),
    ) {
        for (column, name) in [
            (Column::Name, "Sort by name"),
            (Column::Size, "Sort by size"),
            (Column::Done, "Sort by done"),
            (Column::State, "Sort by state"),
            (Column::Speed, "Sort by speed"),
        ] {
            let on = self.table.sorted_by() == Some(column);
            row(ui, Command::Sort(column), name, on);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::tests::client;

    #[tokio::test]
    async fn menu_commands_follow_the_page() {
        let ctx = egui::Context::default();
        let mut c = client(None, &[]);
        assert!(c.can(Command::Review).is_err());
        assert!(c.can(Command::Begin).is_err());
        assert!(c.can(Command::Skip).is_err());
        c.items = vec![Item::fake(1, Phase::Finding, false)];
        c.page = Page::Item(1);
        c.run(Command::CancelReview, &ctx);
        assert!(c.items.is_empty());
        assert_eq!(c.page, Page::Add);
        c.page = Page::List;
        c.run(Command::Sort(Column::Size), &ctx);
        assert_eq!(c.table.sorted_by(), Some(Column::Size));
    }
}
