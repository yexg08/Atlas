use super::*;
use crate::frontend::widgets::ButtonExt;
use crate::platform::file_picker::Pick;

impl Desktop {
    pub(super) fn custom_appearance_cards(
        &mut self,
        cards: &mut Vec<SectionCard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let accents = ["system", "cyan", "blue", "violet", "coral", "green"].map(|value| {
            (
                value,
                label(&format!("settings.atlasAppearance.accents.{value}")),
            )
        });
        let accent = self
            .prefs
            .get::<String>(appearance::ACCENT, "system".into());
        // un color libre no esta en la lista (se muestra con su codigo)
        let mut accents = accents.to_vec();
        if atlas_runtime::theme::parse_hex(&accent).is_some() {
            accents.push((accent.as_str(), accent.clone()));
        }
        cards.push(self.setting_text(
            "atlas-accent",
            "ThemeIcon",
            "settings.atlasAppearance.accent",
            "settings.atlasAppearance.accentDesc",
            vec![self.setting_choices(appearance::ACCENT, &accent, &accents, None, cx)],
        ));
        let materials = ["system", "solid", "black", "mica-alt", "acrylic", "hyperglass"].map(|value| {
            (
                value,
                label(&format!("settings.atlasAppearance.materials.{value}")),
            )
        });
        let material = self
            .prefs
            .get::<String>(appearance::MATERIAL, "system".into());
        cards.push(self.setting_text(
            "atlas-material",
            "ThemeIcon",
            "settings.atlasAppearance.material",
            "settings.atlasAppearance.materialDesc",
            vec![self.setting_choices(appearance::MATERIAL, &material, &materials, None, cx)],
        ));
        cards.push(self.appearance_setting(
            &appearance::SURFACE_OPACITY,
            "atlas-surface-opacity",
            "ThemeIcon",
            "settings.atlasAppearance.surfaceOpacity",
            "settings.atlasAppearance.surfaceDesc",
            "%",
            window,
            cx,
        ));
        if material == "hyperglass" {
            for (setting,id,title) in [
                (&appearance::GLASS_FROST, "atlas-glass-frost", "settings.atlasAppearance.glassFrost"),
                (&appearance::GLASS_TINT, "atlas-glass-tint", "settings.atlasAppearance.glassTint"),
                (&appearance::GLASS_REFRACTION, "atlas-glass-refraction", "settings.atlasAppearance.glassRefraction"),
                (&appearance::GLASS_SATURATION, "atlas-glass-saturation", "settings.atlasAppearance.glassSaturation"),
            ] {
                cards.push(self.appearance_setting(setting,id,"ThemeIcon",title,"settings.atlasAppearance.glassDesc","%",window,cx));
            }
        }
        let path = self
            .prefs
            .get::<String>(appearance::WALLPAPER, String::new());
        let choose = self
            .btn(
                "atlas-wallpaper-choose",
                label("settings.atlasAppearance.choose"),
                Some("ThemeIcon"),
                Tone::Plain,
            )
            .on_click(cx.listener(|this, _, window, cx| this.choose_wallpaper(window, cx)))
            .into_any_element();
        let clear = self
            .btn(
                "atlas-wallpaper-clear",
                label("settings.atlasAppearance.clear"),
                None,
                Tone::Plain,
            )
            .inert(path.is_empty())
            .on_click(cx.listener(|this, _, _, cx| {
                this.wallpaper_generation = this.wallpaper_generation.wrapping_add(1);
                this.wallpaper = None;
                this.prefs.set(appearance::WALLPAPER, "");
                cx.notify();
            }))
            .into_any_element();
        let title = label("settings.atlasAppearance.wallpaper");
        let description = label("settings.atlasAppearance.wallpaperDesc");
        let path = if path.is_empty() {
            description.clone()
        } else {
            format!("{description}\n{path}")
        };
        let card = self.setting(
            "atlas-wallpaper",
            self.glyph("ThemeIcon"),
            title.clone(),
            Some(path.into_any_element()),
            None,
            vec![choose, clear],
        );
        cards.push(SectionCard::new(card, [title, description]));
        cards.push(self.appearance_setting(
            &appearance::BACKGROUND_OPACITY,
            "atlas-wallpaper-opacity",
            "ThemeIcon",
            "settings.atlasAppearance.backgroundOpacity",
            "settings.atlasAppearance.backgroundOpacityDesc",
            "%",
            window,
            cx,
        ));
    }

    fn choose_wallpaper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::FileDialog::new().add_filter(
            label("settings.atlasAppearance.wallpaper"),
            &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
        );
        let Some(picker) = self.start_picker(window, cx, "atlas-wallpaper", dialog, Pick::File) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = picker.choose().await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.decode_wallpaper(path.to_string_lossy().into_owned(), true, window, cx);
            });
        })
        .detach();
    }

    pub(in crate::frontend) fn restore_wallpaper(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self
            .prefs
            .get::<String>(appearance::WALLPAPER, String::new());
        if !path.is_empty() {
            self.decode_wallpaper(path, false, window, cx);
        }
    }

    fn decode_wallpaper(
        &mut self,
        path: String,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wallpaper_generation = self.wallpaper_generation.wrapping_add(1);
        let generation = self.wallpaper_generation;
        let source = std::path::PathBuf::from(&path);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { appearance::decode_wallpaper(&source) })
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.wallpaper_generation != generation {
                    return;
                }
                match result {
                    Ok(image) => {
                        this.wallpaper = Some(image);
                        if save {
                            this.prefs.set(appearance::WALLPAPER, path);
                        }
                    }
                    Err(error) => {
                        log::warn!("wallpaper: {error}");
                        this.notify_toast(
                            crate::frontend::widgets::ToastKind::Error,
                            label("settings.atlasAppearance.error"),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
