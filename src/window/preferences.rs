//! Read and write the window preferences. Validate saved paths in the startup
//! worker.

use super::*;

/// What stays from one start to the next, besides the list.
pub struct Saved {
    pub limits: Limits,
    pub choice: Choice,
    theme: ThemePreference,
    seed: bool,
    pub(super) folder: Option<PathBuf>,
    zoom: f32,
}

impl Saved {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let saved = |key| storage.and_then(|s| s.get_string(key));
        let zoom = saved("zoom").and_then(|z| z.parse().ok()).unwrap_or(1.);
        Self {
            limits: Limits {
                down: saved_speed(saved("down")),
                up: saved_speed(saved("up")),
            },
            choice: Choice::load(saved("network")),
            theme: match saved("theme").as_deref() {
                Some("light") => ThemePreference::Light,
                Some("system") => ThemePreference::System,
                _ => ThemePreference::Dark,
            },
            seed: saved("seed").is_some_and(|s| s == "true"),
            folder: saved("folder").map(PathBuf::from),
            zoom: if (0.5..=3.).contains(&zoom) { zoom } else { 1. },
        }
    }
}

pub(super) fn default_folder() -> PathBuf {
    system::downloads()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Bear Torrent")
}

impl Client {
    /// Take over what was saved.
    pub fn restore(&mut self, saved: Saved, ctx: &egui::Context) {
        self.limits = saved.limits;
        self.kept.choice = Some(saved.choice.clone());
        self.choice = saved.choice;
        self.look.theme = saved.theme;
        self.seed = saved.seed;
        self.folder = saved.folder.unwrap_or_default();
        ctx.set_theme(self.look.theme);
        ctx.set_zoom_factor(saved.zoom);
    }

    /// A changed network choice must survive a crash, so write it at once.
    pub(super) fn keep_choice(&mut self, frame: &mut eframe::Frame) {
        if self.kept.choice.as_ref() == Some(&self.choice) {
            return;
        }
        if let Some(storage) = frame.storage_mut() {
            self.save_settings(storage);
            storage.flush();
            self.kept.choice = Some(self.choice.clone());
        }
    }

    pub(super) fn save_settings(&mut self, storage: &mut dyn eframe::Storage) {
        let chosen = self.kept.away.as_ref().unwrap_or(&self.folder);
        if let Some(folder) = chosen.to_str().filter(|value| !value.is_empty())
        {
            storage.set_string("folder", folder.into());
        }
        storage.set_string("seed", self.seed.to_string());
        for (key, limit) in [("down", self.limits.down), ("up", self.limits.up)]
        {
            storage
                .set_string(key, limit.map_or(0, NonZeroU32::get).to_string());
        }
        storage.set_string("network", self.choice.save());
        storage.set_string("zoom", self.look.zoom.to_string());
        let theme = match self.look.theme {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        };
        storage.set_string("theme", theme.into());
    }
}
