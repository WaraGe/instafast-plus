//! Native Instagram-style hover-expanding left navigation rail for InstaFast Plus.
//!
//! Renders crisp 24x24 SVG icons via `crate::ui::icons` (HiDPI `resvg` -> `gdk4::MemoryTexture`)
//! matching Instagram's native sidebar layout with smooth slide-right hover expansion,
//! live Direct & Notifications badges/dots, real circular user avatar on Profile,
//! native Instagram Search & Notifications triggers, and live theme recoloring.

use crate::core::config::AppConfig;
use crate::ipc::{HudCounters, NavSection, UiAction};
use crate::mods::themes;
use crate::ui::icons::{IconName, make_icon_image, update_icon_image};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, EventControllerMotion, Image, Label, Orientation, Overlay,
    Revealer, RevealerTransitionType,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

const ICON_SIZE: i32 = 24;
const ICON_SLOT_W: i32 = 48;
const ICON_SLOT_H: i32 = 44;
const EXPAND_DURATION_MS: u32 = 180;

struct RailNavEntry {
    button: Button,
    image: Image,
    badge: Label,
    dot: GtkBox,
    inactive_icon: IconName,
    active_icon: IconName,
}

#[derive(Clone)]
pub struct NavRail {
    root: GtkBox,
    brand_img: Image,
    entries: Rc<RefCell<HashMap<NavSection, RailNavEntry>>>,
    revealers: Rc<RefCell<Vec<Revealer>>>,
    active_section: Rc<RefCell<NavSection>>,
    current_color: Rc<RefCell<String>>,
    current_accent: Rc<RefCell<String>>,
    profile_has_avatar: Rc<Cell<bool>>,
    search_img: Image,
    accounts_btn: Button,
    ghost_btn: Button,
    ghost_img: Image,
    ghost_active: Rc<RefCell<bool>>,
    theme_btn: Button,
    theme_img: Image,
    lock_btn: Button,
    lock_img: Image,
    ads_label: Label,
}

impl NavRail {
    pub fn build(config: &AppConfig, action_tx: async_channel::Sender<UiAction>) -> Self {
        let is_en = config.language == crate::core::config::Language::En;
        let palette = themes::resolve_palette(config);
        let fg_color = palette.text.clone();
        let accent_color = palette.accent.clone();

        let root = GtkBox::new(Orientation::Vertical, 3);
        root.add_css_class("if-rail");
        root.set_width_request(69);
        root.set_halign(Align::Start);
        root.set_valign(Align::Fill);
        root.set_vexpand(true);

        let revealers: Rc<RefCell<Vec<Revealer>>> = Rc::new(RefCell::new(Vec::new()));

        // Top Instagram logo + wordmark revealed on hover
        let brand_img = make_icon_image(IconName::InstagramLogo, 26, &fg_color);
        let (brand_btn, brand_rev) =
            make_action_row(&brand_img, "InstaFast", "InstaFast Plus", true, {
                let tx = action_tx.clone();
                move || {
                    let _ = tx.try_send(UiAction::Navigate(NavSection::Feed));
                }
            });
        brand_btn.set_margin_bottom(8);
        revealers.borrow_mut().push(brand_rev);
        root.append(&brand_btn);

        let entries: Rc<RefCell<HashMap<NavSection, RailNavEntry>>> =
            Rc::new(RefCell::new(HashMap::new()));

        // Primary Instagram navigation items
        let primary_items = [
            (
                NavSection::Feed,
                IconName::HomeOutline,
                IconName::HomeFilled,
                if is_en { "Home" } else { "Início" },
                if is_en { "Home (Feed)" } else { "Início (Feed)" },
            ),
            (
                NavSection::Reels,
                IconName::ReelsOutline,
                IconName::ReelsFilled,
                "Reels",
                "Reels",
            ),
            (
                NavSection::Direct,
                IconName::DirectOutline,
                IconName::DirectFilled,
                if is_en { "Messages" } else { "Mensagens" },
                if is_en { "Direct (Messages)" } else { "Direct (Mensagens)" },
            ),
            (
                NavSection::Stories,
                IconName::StoriesRing,
                IconName::StoriesRing,
                "Stories",
                if is_en { "Open Stories" } else { "Abrir Stories" },
            ),
        ];

        for (section, inactive_icon, active_icon, label, tooltip) in primary_items {
            let (entry, rev) = make_nav_entry(
                section,
                inactive_icon,
                active_icon,
                label,
                tooltip,
                &fg_color,
                &action_tx,
            );
            revealers.borrow_mut().push(rev);
            root.append(&entry.button);
            entries.borrow_mut().insert(section, entry);
        }

        // Native Instagram Profile Search (magnifying glass -> Instagram Search drawer)
        let search_img = make_icon_image(IconName::Search, ICON_SIZE, &fg_color);
        let (search_btn, search_rev) = make_action_row(
            &search_img,
            if is_en { "Search" } else { "Pesquisar" },
            if is_en {
                "Search Instagram profiles"
            } else {
                "Pesquisar perfis no Instagram"
            },
            false,
            {
                let tx = action_tx.clone();
                move || {
                    let _ = tx.try_send(UiAction::ToggleIgSearch);
                }
            },
        );
        revealers.borrow_mut().push(search_rev);
        root.append(&search_btn);

        // Native Instagram Notifications (Heart icon + live count / dot)
        let (notif_entry, notif_rev) = make_nav_entry(
            NavSection::Notifications,
            IconName::HeartOutline,
            IconName::HeartFilled,
            if is_en { "Notifications" } else { "Notificações" },
            if is_en {
                "Instagram Notifications"
            } else {
                "Notificações do Instagram"
            },
            &fg_color,
            &action_tx,
        );
        revealers.borrow_mut().push(notif_rev);
        root.append(&notif_entry.button);
        entries
            .borrow_mut()
            .insert(NavSection::Notifications, notif_entry);

        // Followers & Unfollow Tracker, Downloads, Profile (real avatar), Accounts
        let secondary_items = [
            (
                NavSection::Followers,
                IconName::AccountsSwitch,
                IconName::AccountsSwitch,
                if is_en { "Followers" } else { "Seguidores" },
                if is_en {
                    "Followers & Unfollow Tracker"
                } else {
                    "Seguidores & Unfollow Tracker"
                },
            ),
            (
                NavSection::Downloads,
                IconName::Download,
                IconName::Download,
                "Downloads",
                if is_en {
                    "Media Downloads"
                } else {
                    "Downloads de Mídia"
                },
            ),
            (
                NavSection::Profile,
                IconName::ProfileOutline,
                IconName::ProfileFilled,
                if is_en { "Profile" } else { "Perfil" },
                if is_en { "My Profile" } else { "Meu Perfil" },
            ),
            (
                NavSection::Accounts,
                IconName::AccountsSwitch,
                IconName::AccountsSwitch,
                if is_en { "Accounts" } else { "Contas" },
                if is_en {
                    "Isolated Accounts"
                } else {
                    "Contas Isoladas"
                },
            ),
        ];

        let mut accounts_btn_opt = None;
        for (section, inactive_icon, active_icon, label, tooltip) in secondary_items {
            let (entry, rev) = make_nav_entry(
                section,
                inactive_icon,
                active_icon,
                label,
                tooltip,
                &fg_color,
                &action_tx,
            );
            if section == NavSection::Profile {
                entry.image.add_css_class("if-rail-avatar");
            }
            if section == NavSection::Accounts {
                accounts_btn_opt = Some(entry.button.clone());
            }
            revealers.borrow_mut().push(rev);
            root.append(&entry.button);
            entries.borrow_mut().insert(section, entry);
        }
        let accounts_btn = accounts_btn_opt.expect("accounts button created");

        // Spacer pushing bottom controls to the bottom of the rail
        let spacer = GtkBox::new(Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        root.append(&spacer);

        // Ads blocked mini counter
        let ads_label = Label::new(Some("0 ads"));
        ads_label.add_css_class("if-rail-counter");
        ads_label.set_halign(Align::Center);
        ads_label.set_tooltip_text(Some(if is_en {
            "Ads blocked in this session"
        } else {
            "Anúncios bloqueados nesta sessão"
        }));
        root.append(&ads_label);

        // Quick Ghost Mode toggle
        let ghost_img = make_icon_image(IconName::Ghost, ICON_SIZE, &fg_color);
        let (ghost_btn, ghost_rev) = make_action_row(
            &ghost_img,
            if is_en { "Ghost" } else { "Fantasma" },
            if is_en {
                "Toggle Ghost Mode (Stories/Direct/Live)"
            } else {
                "Alternar Modo Fantasma (Stories/Direct/Live)"
            },
            false,
            {
                let tx = action_tx.clone();
                move || {
                    let _ = tx.try_send(UiAction::ToggleGhostAll);
                }
            },
        );
        revealers.borrow_mut().push(ghost_rev);
        root.append(&ghost_btn);

        // Quick Theme toggle (respects hide_theme_button)
        let theme_img = make_icon_image(IconName::ThemeContrast, ICON_SIZE, &fg_color);
        let (theme_btn, theme_rev) = make_action_row(
            &theme_img,
            if is_en { "Theme" } else { "Tema" },
            if is_en {
                "Toggle theme (Light / Dark)"
            } else {
                "Alternar tema (Claro / Escuro)"
            },
            false,
            {
                let tx = action_tx.clone();
                move || {
                    let _ = tx.try_send(UiAction::ToggleTheme);
                }
            },
        );
        revealers.borrow_mut().push(theme_rev);
        root.append(&theme_btn);

        // Quick App Lock button
        let lock_img = make_icon_image(IconName::Lock, ICON_SIZE, &fg_color);
        let (lock_btn, lock_rev) = make_action_row(
            &lock_img,
            if is_en { "Lock" } else { "Bloquear" },
            if is_en {
                "Lock application"
            } else {
                "Bloquear aplicativo"
            },
            false,
            {
                let tx = action_tx.clone();
                move || {
                    let _ = tx.try_send(UiAction::LockApp);
                }
            },
        );
        revealers.borrow_mut().push(lock_rev);
        root.append(&lock_btn);

        // Bottom Instagram-native icons: 3-line Menu (Settings) & 3-squares pyramid (Vault / More)
        let (settings_entry, settings_rev) = make_nav_entry(
            NavSection::Settings,
            IconName::MenuHamburger,
            IconName::MenuHamburger,
            if is_en { "More" } else { "Mais" },
            if is_en {
                "Menu & Settings"
            } else {
                "Menu & Configurações"
            },
            &fg_color,
            &action_tx,
        );
        revealers.borrow_mut().push(settings_rev);
        root.append(&settings_entry.button);
        entries
            .borrow_mut()
            .insert(NavSection::Settings, settings_entry);

        let (vault_entry, vault_rev) = make_nav_entry(
            NavSection::Vault,
            IconName::MoreAppsPyramid,
            IconName::MoreAppsPyramid,
            if is_en { "Vault" } else { "Cofre" },
            if is_en {
                "Vault (Anti-Delete & View Once)"
            } else {
                "Cofre (Anti-Delete & View Once)"
            },
            &fg_color,
            &action_tx,
        );
        revealers.borrow_mut().push(vault_rev);
        root.append(&vault_entry.button);
        entries.borrow_mut().insert(NavSection::Vault, vault_entry);

        // Smooth native-Instagram hover expansion over the left edge of the WebView
        let hover_gen = Rc::new(Cell::new(0u64));
        let motion = EventControllerMotion::new();
        {
            let root_c = root.clone();
            let revs = revealers.clone();
            let gen_c = hover_gen.clone();
            motion.connect_enter(move |_, _, _| {
                gen_c.set(gen_c.get().wrapping_add(1));
                root_c.add_css_class("expanded");
                for rev in revs.borrow().iter() {
                    rev.set_reveal_child(true);
                }
            });
        }
        {
            let root_c = root.clone();
            let revs = revealers.clone();
            let gen_c = hover_gen.clone();
            motion.connect_leave(move |_| {
                let target_gen = gen_c.get().wrapping_add(1);
                gen_c.set(target_gen);
                let root_t = root_c.clone();
                let revs_t = revs.clone();
                let gen_t = gen_c.clone();
                glib::timeout_add_local_once(Duration::from_millis(140), move || {
                    if gen_t.get() != target_gen {
                        return;
                    }
                    root_t.remove_css_class("expanded");
                    for rev in revs_t.borrow().iter() {
                        rev.set_reveal_child(false);
                    }
                });
            });
        }
        root.add_controller(motion);

        let rail = Self {
            root,
            brand_img,
            entries,
            revealers,
            active_section: Rc::new(RefCell::new(NavSection::Feed)),
            current_color: Rc::new(RefCell::new(fg_color)),
            current_accent: Rc::new(RefCell::new(accent_color)),
            profile_has_avatar: Rc::new(Cell::new(false)),
            search_img,
            accounts_btn,
            ghost_btn,
            ghost_img,
            ghost_active: Rc::new(RefCell::new(false)),
            theme_btn,
            theme_img,
            lock_btn,
            lock_img,
            ads_label,
        };
        rail.sync_config(config);
        rail.set_active(NavSection::Feed);
        rail
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn set_active(&self, active: NavSection) {
        *self.active_section.borrow_mut() = active;
        let color = self.current_color.borrow().clone();
        let has_avatar = self.profile_has_avatar.get();
        for (section, entry) in self.entries.borrow().iter() {
            let is_active = *section == active;
            if is_active {
                entry.button.add_css_class("active");
            } else {
                entry.button.remove_css_class("active");
            }
            if *section == NavSection::Profile && has_avatar {
                continue;
            }
            let icon = if is_active {
                entry.active_icon
            } else {
                entry.inactive_icon
            };
            update_icon_image(&entry.image, icon, ICON_SIZE, &color);
        }
    }

    /// Sets or clears the logged-in user's circular avatar texture on the Profile rail button.
    pub fn set_profile_avatar(&self, texture: Option<&gtk4::gdk::Texture>) {
        if let Some(entry) = self.entries.borrow().get(&NavSection::Profile) {
            if let Some(tex) = texture {
                self.profile_has_avatar.set(true);
                entry.image.set_paintable(Some(tex));
                entry.image.set_pixel_size(26);
            } else {
                self.profile_has_avatar.set(false);
                let color = self.current_color.borrow().clone();
                let is_active = *self.active_section.borrow() == NavSection::Profile;
                let icon = if is_active {
                    entry.active_icon
                } else {
                    entry.inactive_icon
                };
                update_icon_image(&entry.image, icon, ICON_SIZE, &color);
            }
        }
    }

    /// Updates the live unread Direct messages counter badge.
    pub fn set_direct_unread(&self, count: u32) {
        if let Some(entry) = self.entries.borrow().get(&NavSection::Direct) {
            if count > 0 {
                let text = if count > 99 {
                    "99+".to_owned()
                } else {
                    count.to_string()
                };
                entry.badge.set_text(&text);
                entry.badge.set_visible(true);
            } else {
                entry.badge.set_visible(false);
            }
        }
    }

    /// Updates the live Instagram Notifications counter badge or unread dot.
    pub fn set_notifications_badge(&self, count: u32, has_dot: bool) {
        if let Some(entry) = self.entries.borrow().get(&NavSection::Notifications) {
            if count > 0 {
                let text = if count > 99 {
                    "99+".to_owned()
                } else {
                    count.to_string()
                };
                entry.badge.set_text(&text);
                entry.badge.set_visible(true);
                entry.dot.set_visible(false);
            } else if has_dot {
                entry.badge.set_visible(false);
                entry.dot.set_visible(true);
            } else {
                entry.badge.set_visible(false);
                entry.dot.set_visible(false);
            }
        }
    }

    pub fn sync_config(&self, config: &AppConfig) {
        let palette = themes::resolve_palette(config);
        let color = palette.text.clone();
        let accent = palette.accent.clone();
        *self.current_color.borrow_mut() = color.clone();
        *self.current_accent.borrow_mut() = accent.clone();

        self.theme_btn.set_visible(!config.hide_theme_button);
        self.accounts_btn.set_visible(config.multi_account_enabled);
        self.lock_btn.set_visible(config.app_lock_enabled);

        let any_ghost = config.ghost_story
            || config.ghost_live
            || config.ghost_direct
            || config.anti_typing
            || config.hide_online_status;
        *self.ghost_active.borrow_mut() = any_ghost;
        if any_ghost {
            self.ghost_btn.add_css_class("active-accent");
        } else {
            self.ghost_btn.remove_css_class("active-accent");
        }

        if config.customize_nav_bar {
            self.root.add_css_class("compact");
        } else {
            self.root.remove_css_class("compact");
        }

        // Recolor all crisp SVG icons for the active theme
        update_icon_image(&self.brand_img, IconName::InstagramLogo, 26, &color);
        update_icon_image(&self.search_img, IconName::Search, ICON_SIZE, &color);
        update_icon_image(
            &self.ghost_img,
            IconName::Ghost,
            ICON_SIZE,
            if any_ghost { &accent } else { &color },
        );
        update_icon_image(&self.theme_img, IconName::ThemeContrast, ICON_SIZE, &color);
        update_icon_image(&self.lock_img, IconName::Lock, ICON_SIZE, &color);

        let active = *self.active_section.borrow();
        self.set_active(active);
        let _ = self.revealers.borrow().len();
    }

    pub fn sync_counters(&self, counters: &HudCounters) {
        self.ads_label
            .set_text(&format!("{} ads", counters.ads_blocked));

        let entries = self.entries.borrow();
        if let Some(entry) = entries.get(&NavSection::Downloads) {
            if counters.active_downloads > 0 {
                entry.badge.set_text(&counters.active_downloads.to_string());
                entry.badge.set_visible(true);
            } else {
                entry.badge.set_visible(false);
            }
        }
        if let Some(entry) = entries.get(&NavSection::Vault) {
            if counters.vault_items > 0 {
                entry.badge.set_text(&counters.vault_items.to_string());
                entry.badge.set_visible(true);
            } else {
                entry.badge.set_visible(false);
            }
        }
        if let Some(entry) = entries.get(&NavSection::Followers) {
            if counters.unfollowers_count > 0 {
                entry
                    .badge
                    .set_text(&counters.unfollowers_count.to_string());
                entry.badge.set_visible(true);
            } else {
                entry.badge.set_visible(false);
            }
        }
    }
}

fn make_label_revealer(text: &str) -> Revealer {
    let lbl = Label::new(Some(text));
    lbl.add_css_class("if-rail-item-label");
    lbl.set_halign(Align::Start);
    lbl.set_valign(Align::Center);
    lbl.set_single_line_mode(true);

    let rev = Revealer::new();
    rev.set_transition_type(RevealerTransitionType::SlideRight);
    rev.set_transition_duration(EXPAND_DURATION_MS);
    rev.set_reveal_child(false);
    rev.set_child(Some(&lbl));
    rev
}

fn make_action_row<F: Fn() + 'static>(
    image: &Image,
    label_text: &str,
    tooltip: &str,
    is_brand: bool,
    on_click: F,
) -> (Button, Revealer) {
    let btn = Button::new();
    btn.add_css_class(if is_brand {
        "if-rail-brand-btn"
    } else {
        "if-rail-btn"
    });
    btn.set_tooltip_text(Some(tooltip));
    btn.set_hexpand(true);

    let icon_wrap = GtkBox::new(Orientation::Horizontal, 0);
    icon_wrap.set_width_request(ICON_SLOT_W);
    icon_wrap.set_height_request(ICON_SLOT_H);
    icon_wrap.set_halign(Align::Center);
    icon_wrap.set_valign(Align::Center);
    image.set_halign(Align::Center);
    image.set_valign(Align::Center);
    image.set_hexpand(true);
    icon_wrap.append(image);

    let rev = make_label_revealer(label_text);
    let row = GtkBox::new(Orientation::Horizontal, 0);
    row.set_halign(Align::Start);
    row.set_valign(Align::Center);
    row.append(&icon_wrap);
    row.append(&rev);
    btn.set_child(Some(&row));

    btn.connect_clicked(move |_| on_click());
    (btn, rev)
}

fn make_nav_entry(
    section: NavSection,
    inactive_icon: IconName,
    active_icon: IconName,
    label_text: &str,
    tooltip: &str,
    color_hex: &str,
    action_tx: &async_channel::Sender<UiAction>,
) -> (RailNavEntry, Revealer) {
    let btn = Button::new();
    btn.add_css_class("if-rail-btn");
    btn.set_tooltip_text(Some(tooltip));
    btn.set_hexpand(true);

    let image = make_icon_image(inactive_icon, ICON_SIZE, color_hex);
    image.set_halign(Align::Center);
    image.set_valign(Align::Center);

    let badge = Label::new(None);
    badge.add_css_class("if-rail-badge");
    badge.set_halign(Align::End);
    badge.set_valign(Align::Start);
    badge.set_margin_top(4);
    badge.set_margin_end(5);
    badge.set_visible(false);

    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.add_css_class("if-rail-dot");
    dot.set_halign(Align::End);
    dot.set_valign(Align::Start);
    dot.set_margin_top(8);
    dot.set_margin_end(9);
    dot.set_visible(false);

    let overlay = Overlay::new();
    overlay.set_width_request(ICON_SLOT_W);
    overlay.set_height_request(ICON_SLOT_H);
    overlay.set_child(Some(&image));
    overlay.add_overlay(&badge);
    overlay.add_overlay(&dot);
    overlay.set_halign(Align::Center);
    overlay.set_valign(Align::Center);

    let rev = make_label_revealer(label_text);
    let row = GtkBox::new(Orientation::Horizontal, 0);
    row.set_halign(Align::Start);
    row.set_valign(Align::Center);
    row.append(&overlay);
    row.append(&rev);
    btn.set_child(Some(&row));

    let tx = action_tx.clone();
    btn.connect_clicked(move |_| {
        let action = match section {
            NavSection::Stories => UiAction::OpenStories,
            NavSection::Notifications => UiAction::ToggleIgNotifications,
            NavSection::Search => UiAction::ToggleIgSearch,
            _ => UiAction::Navigate(section),
        };
        let _ = tx.try_send(action);
    });

    (
        RailNavEntry {
            button: btn,
            image,
            badge,
            dot,
            inactive_icon,
            active_icon,
        },
        rev,
    )
}
