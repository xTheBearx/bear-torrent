//! Derive the network indicator and draw the main window status bar.

use super::*;

#[derive(Debug, PartialEq, Eq)]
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
            Network::Missing(None) => Self {
                message: "Waiting for a VPN. Nothing connects.".into(),
                label: "⚠ VPN off",
                signal: Signal::Offline,
            },
            Network::Missing(Some(name)) => Self {
                message: format!(
                    "Waiting for “{}”. Nothing connects.",
                    safety::clean(name)
                ),
                label: "⚠ Not connected",
                signal: Signal::Offline,
            },
        }
    }
}

impl Client {
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let shown = match self.page {
            Page::Item(id) => self.item(id).and_then(|i| i.progress().rates),
            _ => None,
        };
        let status = NetworkStatus::new(&self.engine.network().borrow());
        let text = shown.map_or(status.message, |r| r.to_string());
        let first = |phase| {
            let mut found =
                self.items.iter().filter(|i| i.progress().phase() == phase);
            let first = found.next()?.id;
            Some((first, 1 + found.count()))
        };
        let (failed, review) = (first(Phase::Failed), first(Phase::Review));
        let mut chosen = None;
        egui::Panel::bottom("status")
            .exact_size(STATUS_BAR)
            .frame(bar(c.chrome))
            .show(ui, |ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    let settings = Command::Settings(settings::Page::Network);
                    let network = match status.signal {
                        Signal::Offline => alarm(ui, status.label, c.warn),
                        signal => {
                            let color = if signal == Signal::Vpn {
                                c.pass
                            } else {
                                c.text
                            };
                            let fact = RichText::new(status.label).color(color);
                            crate::controls::fact(ui, fact)
                        }
                    };
                    if network
                        .on_hover_text("What downloads may connect through")
                        .clicked()
                    {
                        chosen = Some(settings);
                    }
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
                        if alarm(ui, &text, fill)
                            .on_hover_text("Show it")
                            .clicked()
                        {
                            self.table.select(id);
                            self.page = Page::Item(id);
                        }
                    }
                    let zoom = ui.ctx().zoom_factor();
                    if zoom != 1. {
                        let text = format!("{:.0} %", zoom * 100.);
                        let zoom = crate::controls::fact(ui, text.into());
                        if zoom.on_hover_text("Back to 100 %").clicked() {
                            chosen = Some(Command::Normal);
                        }
                    }
                    ui.with_layout(
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(text).truncate());
                        },
                    );
                });
            });
        if let Some(command) = chosen {
            self.run(command, ui.ctx());
        }
    }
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
}
