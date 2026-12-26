//! applies the Atlas theme with the settings of Task Manager
//!
//! the control center writes the theme and this reads it at start and while open
//! each revision is applied once so later changes made here are respected

use super::{Desktop, FrontendAction, appearance};
use argus_app::settings::Theme as ManagerTheme;
use atlas_runtime::theme::{self, Material, Mode};
use gpui_kit::{Context, Window};

/// the revision already applied (kept with the preferences of Task Manager)
const APPLIED: &str = "atlasAppearance.themeRevision";

fn accent_name(accent: Option<u32>) -> String {
    accent.map_or_else(|| "system".into(), theme::hex)
}

/// pure black is a material of Task Manager and mica is what it calls system
fn material_name(mode: Mode, material: Material) -> &'static str {
    match (mode, material) {
        (Mode::Black, _) => "black",
        (_, Material::Mica) => "system",
        (_, Material::Acrylic) => "acrylic",
        (_, Material::Solid) => "solid",
        (_, Material::Glass) => "hyperglass",
    }
}

fn manager_theme(mode: Mode) -> ManagerTheme {
    match mode {
        Mode::System => ManagerTheme::System,
        Mode::Light => ManagerTheme::Light,
        Mode::Dark | Mode::Black => ManagerTheme::Dark,
    }
}

impl Desktop {
    pub(super) fn follow_atlas_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shared) = theme::load() else { return };
        if self.prefs.get::<u64>(APPLIED, 0) == shared.revision {
            return;
        }
        self.prefs.set(APPLIED, shared.revision);
        self.prefs.set(appearance::ACCENT, accent_name(shared.accent));
        self.prefs.set(appearance::MATERIAL, material_name(shared.mode, shared.material));
        self.act(
            FrontendAction::Invoke(crate::app_command::UiCommand::SetTheme {
                theme: manager_theme(shared.mode),
            }),
            window,
            cx,
        );
        self.set_theme(self.nav.palette.dark, window, cx);
        window.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_theme_uses_the_names_of_task_manager() {
        assert_eq!(accent_name(None), "system");
        assert_eq!(accent_name(Some(0xFF66AA)), "#FF66AA");
        assert_eq!(material_name(Mode::Dark, Material::Mica), "system");
        assert_eq!(material_name(Mode::Light, Material::Glass), "hyperglass");
        assert_eq!(material_name(Mode::Black, Material::Acrylic), "black");
        assert_eq!(manager_theme(Mode::Black), ManagerTheme::Dark);
    }
}
