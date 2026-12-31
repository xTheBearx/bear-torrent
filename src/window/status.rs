//! Derive the network indicator and draw the main window status bar.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Signal {
    Ordinary,
    Vpn,
    Offline,
}

struct NetworkStatus {
    message: String,
    label: &'static str,
    signal: Signal,
}

impl NetworkStatus {
    fn missing(name: Option<&str>) -> Self {
        match name {
            None => Self {
                message: "Waiting for a VPN. Nothing connects.".into(),
                label: "⚠ VPN off",
                signal: Signal::Offline,
            },
            Some(name) => Self {
                message: format!(
                    "Waiting for “{}”. Nothing connects.",
                    safety::clean(name)
                ),
                label: "⚠ Not connected",
                signal: Signal::Offline,
            },
        }
    }

    // Read one snapshot so a reconnect cannot mix a label and warning.
    fn new(network: &Network) -> Self {
        match network {
            Network::Any => Self {
                message: "Other people can see your IP address. Pieces may \
                          upload while downloading."
                    .into(),
                label: "Any network",
                signal: Signal::Ordinary,
            },
            Network::Only(a) => Self {
                message: format!(
                    "Connecting only through “{}”.",
                    safety::clean(&a.name)
                ),
                label: if a.vpn { "✓ VPN on" } else { "One network" },
                signal: if a.vpn { Signal::Vpn } else { Signal::Ordinary },
            },
            Network::Missing(name) => Self::missing(name.as_deref()),
        }
    }

    fn button(&self, ui: &mut egui::Ui) -> Option<Command> {
        let c = colors(ui);
        let settings =
            Command::System(SystemAction::Settings(settings::Page::Network));
        let network = match self.signal {
            Signal::Offline => alarm(ui, self.label, c.warn),
            signal => {
                let color = if signal == Signal::Vpn {
                    c.pass
                } else {
                    c.text
                };
                let fact = RichText::new(self.label).color(color);
                crate::controls::fact(ui, fact)
            }
        };
        network
            .on_hover_text("What downloads may connect through")
            .clicked()
            .then_some(settings)
    }
}

/// Nothing to change here, so it is no button.
fn version(ui: &mut egui::Ui) {
    let text = concat!("v", env!("CARGO_PKG_VERSION"));
    ui.weak(text).on_hover_text("Version of Bear Torrent");
    ui.separator();
}

fn reset_zoom(ui: &mut egui::Ui) -> Option<Command> {
    let zoom = ui.ctx().zoom_factor();
    if zoom != 1. {
        let text = format!("{:.0} %", zoom * 100.);
        let zoom = crate::controls::fact(ui, text.into());
        if zoom.on_hover_text("Back to 100 %").clicked() {
            return Some(Command::Appearance(Appearance::Normal));
        }
    }
    None
}

impl Client {
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let mut status = NetworkStatus::new(&self.engine.network().borrow());
        if let Page::Item(id) = self.page {
            if let Some(rates) = self.item(id).and_then(|i| i.progress().rates)
            {
                status.message = rates.to_string();
            }
        }
        let mut chosen = None;
        egui::Panel::bottom("status")
            .exact_size(STATUS_BAR)
            .frame(bar(c.chrome))
            .show(ui, |ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    version(ui);
                    chosen = status.button(ui);
                    self.alerts(ui);
                    chosen = reset_zoom(ui).or(chosen);
                    status_message(ui, status.message);
                });
            });
        if let Some(command) = chosen {
            self.run(command, ui.ctx());
        }
    }

    fn alerts(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let first = |phase| {
            let mut found =
                self.items.iter().filter(|i| i.progress().phase() == phase);
            let first = found.next()?.id;
            Some((first, 1 + found.count()))
        };
        let (failed, review) = (first(Phase::Failed), first(Phase::Review));
        for (found, text, fill) in [
            (failed, "✕ failed", c.fail),
            (review, "⚠ to review", c.warn),
        ] {
            let Some((id, n)) = found else { continue };
            // Its own page says it already.
            if self.page == Page::Item(id) {
                continue;
            }
            let (sign, word) = text.split_once(' ').unwrap();
            let text = format!("{sign} {n} {word}");
            if alarm(ui, &text, fill).on_hover_text("Show it").clicked() {
                self.table.select(id);
                self.page = Page::Item(id);
            }
        }
    }
}

fn status_message(ui: &mut egui::Ui, text: String) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(text).truncate());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Adapter;

    #[test]
    fn missing_networks_never_show_a_connected_indicator() {
        for name in [None, Some("Tunnel".into())] {
            let network = Network::Missing(name);
            let status = NetworkStatus::new(&network);
            assert_eq!(status.signal, Signal::Offline);
            assert!(status.message.contains("Nothing connects."));
            assert!(status.label.starts_with('⚠'));
        }
    }

    #[test]
    fn only_a_connected_vpn_gets_the_vpn_indicator() {
        let mut adapter = Adapter {
            name: "Tunnel".into(),
            index: 2,
            ip: std::net::Ipv4Addr::LOCALHOST.into(),
            vpn: false,
        };
        let plain = NetworkStatus::new(&Network::Only(adapter.clone()));
        assert_eq!(plain.signal, Signal::Ordinary);
        assert_eq!(plain.label, "One network");
        adapter.vpn = true;
        let vpn = NetworkStatus::new(&Network::Only(adapter));
        assert_eq!(vpn.signal, Signal::Vpn);
        assert_eq!(vpn.label, "✓ VPN on");
        assert_eq!(NetworkStatus::new(&Network::Any).signal, Signal::Ordinary);
    }

    fn words(shape: &egui::Shape, all: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => all.push(text.galley.text().into()),
            egui::Shape::Vec(shapes) => {
                shapes.iter().for_each(|shape| words(shape, all))
            }
            _ => {}
        }
    }

    /// A release takes its name and its files from the same line.
    #[tokio::test]
    async fn the_version_shown_is_always_the_one_in_the_manifest() {
        let manifest = include_str!("../../Cargo.toml");
        let version = manifest
            .lines()
            .find_map(|line| {
                line.strip_prefix("version = \"")?.strip_suffix('"')
            })
            .unwrap();
        let mut client = crate::window::tests::client(None, &[]);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output =
            ctx.run_ui(Default::default(), |ui| client.status_bar(ui));
        output.textures_delta.clear();
        let mut shown = Vec::new();
        for clipped in &output.shapes {
            words(&clipped.shape, &mut shown);
        }
        assert!(shown.contains(&format!("v{version}")), "{shown:?}");
    }
}
