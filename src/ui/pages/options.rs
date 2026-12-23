//! Settings and Phone view.

use super::*;
use crate::fmt;
use crate::settings::Settings;
use egui_phosphor::regular as ph;

const CHANNEL: &str = "https://www.youtube.com/@TheLinuxITGuy";

/// Decoded once, then kept by egui.
fn channel_logo(ctx: &Context) -> TextureHandle {
    let id = Id::unique("channel-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let i = image::load_from_memory(include_bytes!("../../../assets/channel.png")).expect("built-in logo").to_rgba8();
    let i = ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
    let t = ctx.load_texture("channel-logo", i, TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)));
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

pub fn settings(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    let s0 = a.settings.clone();
    let mut reset = false;
    let mut check = false;
    let mut saver = false;
    let mut open = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width(760f32.min(ui.available_width()));
        ui.spacing_mut().item_spacing.y = 9.0;
        let s = &mut a.settings;
        let row = |ui: &mut Ui, name: &str, help: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(430f32.min(ui.available_width() * 0.55));
                    ui.spacing_mut().item_spacing.y = 1.0;
                    text(ui, t(name), 15.0, p.text);
                    if !help.is_empty() {
                        ui.add(Label::new(RichText::new(help).size(13.0).color(p.dim)).wrap());
                    }
                });
                add(ui);
            });
        };
        let toggle = |ui: &mut Ui, v: &mut bool, name: &str| {
            let r = ui.checkbox(v, "");
            named(ui, &r, t(name));
        };
        title(ui, t("Appearance"), 18.0);
        row(ui, "Language", "Longer explanations are in English for now.", &mut |ui| {
            let sys = t("Match system").to_owned();
            let now = crate::i18n::LANGUAGES.iter().find(|l| l.0 == s.language).map_or(sys.clone(), |l| l.1.into());
            combo(ui, t("Language"), 190.0, now, |ui| {
                ui.selectable_value(&mut s.language, String::new(), sys);
                for (c, n) in crate::i18n::LANGUAGES {
                    ui.selectable_value(&mut s.language, c.into(), n);
                }
            });
        });
        row(ui, "Colors", "Match system follows your Omarchy theme and changes with it.", &mut |ui| {
            combo(ui, t("Colors"), 190.0, t(s.tint.name()), |ui| {
                for x in crate::settings::Tint::ALL {
                    ui.selectable_value(&mut s.tint, x, t(x.name()));
                }
            });
        });
        row(ui, "Saturation", "", &mut |ui| {
            let r = ui.add(Slider::new(&mut s.saturation, 0..=10));
            named(ui, &r, t("Saturation"));
        });
        row(ui, "Text size", "", &mut |ui| {
            combo(ui, t("Text size"), 100.0, format!("{}%", s.text_size), |ui| {
                for x in [100, 110, 125, 150, 175, 200] {
                    ui.selectable_value(&mut s.text_size, x, format!("{x}%"));
                }
            });
        });
        row(ui, "High contrast", "", &mut |ui| toggle(ui, &mut s.high_contrast, "High contrast"));
        row(ui, "Glow", "", &mut |ui| toggle(ui, &mut s.glow, "Glow"));
        row(ui, "Striped rows", "", &mut |ui| toggle(ui, &mut s.row_highlights, "Striped rows"));
        ui.separator();
        title(ui, t("Measuring"), 18.0);
        row(ui, "Update speed", "Faster updates use a little more processor time.", &mut |ui| {
            let names = [(500, "Fast (0.5 s)"), (1000, "Normal (1 s)"), (2000, "Slow (2 s)"), (5000, "Very slow (5 s)")];
            combo(ui, t("Update speed"), 150.0, names.iter().find(|n| n.0 == s.interval_ms).map_or("Custom", |n| t(n.1)), |ui| {
                for (v, n) in names {
                    ui.selectable_value(&mut s.interval_ms, v, t(n));
                }
            });
        });
        row(ui, "Animation", "How often moving graphs are drawn. Drawing nearly stops while the window can't be seen.", &mut |ui| {
            combo(ui, t("Animation"), 150.0, format!("{} fps", s.frame_rate), |ui| {
                for v in [1, 5, 10, 15, 30, 60, 120] {
                    ui.selectable_value(&mut s.frame_rate, v, format!("{v} fps"));
                }
            });
        });
        row(ui, "Temperature unit", "", &mut |ui| {
            ui.radio_value(&mut s.fahrenheit, false, "°C");
            ui.radio_value(&mut s.fahrenheit, true, "°F");
        });
        row(ui, "Network rates", "", &mut |ui| {
            ui.radio_value(&mut s.bits, false, t("Bytes"));
            ui.radio_value(&mut s.bits, true, t("Bits"));
        });
        row(ui, "Include TLIG Benchmark in the process list", "", &mut |ui| toggle(ui, &mut s.include_self, "Include TLIG Benchmark in the process list"));
        ui.separator();
        title(ui, t("Window"), 18.0);
        row(ui, "Keep an icon in the notification area after closing", "A live CPU and memory meter. Its menu opens this window again.", &mut |ui| toggle(ui, &mut s.close_to_tray, "Keep an icon in the notification area after closing"));
        row(ui, "Popout skin", "The popout is a small window with the main readings.", &mut |ui| {
            let (skins, errors) = crate::ui::popout::skins();
            let now = skins.iter().find(|k| k.id == s.skin).map_or("Default".into(), |k| k.name.clone());
            combo(ui, t("Popout skin"), 140.0, now, |ui| {
                for k in &skins {
                    ui.selectable_value(&mut s.skin, k.id.clone(), &k.name).on_hover_text(&k.description);
                }
            });
            if ui.button(ph::PICTURE_IN_PICTURE).on_hover_text("Open the popout").clicked() {
                open = Some("popout");
            }
            if ui.button(ph::FOLDER_OPEN).on_hover_text("Open the skins folder").clicked() {
                open = Some("skins");
            }
            if ui.button(ph::ARROWS_CLOCKWISE).on_hover_text("Reload skins").clicked() {
                crate::ui::popout::reload();
            }
            if !errors.is_empty() {
                text(ui, ph::WARNING, 18.0, p.warn).on_hover_text(errors.join("\n"));
            }
        });
        row(ui, "Screensaver", "Driven by how busy the computer is. F12 starts it, Escape ends it.", &mut |ui| saver |= ui.button(t("Start")).clicked());
        ui.separator();
        title(ui, t("Updates"), 18.0);
        row(ui, "Check when the app starts", "Asks GitHub for the newest version number. Nothing about this computer is sent.", &mut |ui| toggle(ui, &mut s.check_updates, "Check when the app starts"));
        ui.horizontal_wrapped(|ui| {
            check = ui.add_enabled(!a.update.running(), Button::new(t("Check now"))).clicked();
            text(ui, format!("Version {}", env!("CARGO_PKG_VERSION")), 14.0, p.dim);
            match &a.update.value {
                _ if a.update.running() => drop(ui.spinner()),
                Some(Ok(Some(v))) => {
                    text(ui, format!("{v} is available"), 14.0, p.good);
                    if ui.link(t("Download")).clicked() {
                        open = Some("releases");
                    }
                }
                Some(Ok(None)) => drop(text(ui, "This is the newest version.", 14.0, p.good)),
                Some(Err(e)) => drop(text(ui, e, 14.0, p.warn)),
                None => {}
            }
        });
        ui.separator();
        reset = ui.button(t("Reset all settings…")).clicked();
        ui.add_space(4.0);
        text(ui, "TLIG Benchmark is free and open source under the MIT license. It has no accounts, ads, paid features or tracking.", 13.5, p.dim);
        text(ui, "Keys: Ctrl+1 to 9 pages, Ctrl+F search, Ctrl+R record, Space freeze, Ctrl+B menu, F12 screensaver, Ctrl+Q quit.", 13.5, p.dim);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let logo = Image::new(&channel_logo(ui.ctx())).fit_to_exact_size(vec2(64.0, 64.0)).corner_radius(12.0).sense(Sense::click()).alt_text("The Linux IT Guy logo");
            let logo = ui.add(logo).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(CHANNEL);
            named(ui, &logo, "The Linux IT Guy logo");
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(10.0);
                title(ui, "The Linux IT Guy", 18.0);
                let link = ui.link(RichText::new(format!("{}  youtube.com/@TheLinuxITGuy", ph::YOUTUBE_LOGO)).size(14.0).color(p.accent)).on_hover_text(CHANNEL);
                named(ui, &link, "The Linux IT Guy on YouTube");
                if logo.clicked() || link.clicked() {
                    open = Some("channel");
                }
            });
        });
    });
    if a.settings.language != s0.language {
        crate::i18n::set(&a.settings.language);
    }
    if saver {
        a.start_saver(&a.ctx.clone());
    }
    if check {
        a.update.start(&a.ctx.clone(), crate::update::check);
    }
    match open {
        Some("popout") => {
            // The popout reads the chosen skin from the settings file.
            let r = a.settings.save().and_then(|_| crate::tray::launch(&["--popout"]));
            if let Err(e) = r {
                a.fail(e);
            }
        }
        Some("skins") => {
            let d = crate::paths::skins();
            let _ = std::fs::create_dir_all(&d);
            open_path(a, d);
        }
        Some("channel") => open_path(a, CHANNEL.into()),
        Some(_) => open_path(a, crate::update::page().into()),
        None => {}
    }
    if reset {
        a.ask("Reset all settings?", "Every setting goes back to how it was when first installed. Recordings, benchmark results and paired phones stay.", "Reset", |a| {
            a.settings = Settings { page: a.settings.page.clone(), ..Default::default() };
            a.sync_remote();
        });
    }
}

pub fn phone(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    let mut on = a.settings.remote;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width(720f32.min(ui.available_width()));
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.label("Watch this computer from any phone or tablet, in its browser. There is no app to install. The phone can only look: it can't change anything here.");
        if ui.checkbox(&mut on, t("Allow phones to connect")).changed() {
            a.settings.remote = on;
            a.sync_remote();
        }
        if let Some(e) = &a.remote_error {
            notice(ui, &p, p.bad, e);
        }
        let Some(r) = &a.remote else { return };
        let mut forget = None;
        match r.pairing() {
            None => {
                if ui.button(format!("{}  {}", ph::DEVICE_MOBILE, t("Pair a phone"))).clicked() {
                    r.open_pairing();
                }
            }
            Some((code, left)) => {
                let ip = {
                    // Asking the system for its addresses starts a program, so not on every frame.
                    let id = Id::unique("addresses");
                    let now = ui.input(|i| i.time);
                    match ui.data(|d| d.get_temp::<(f64, Vec<std::net::IpAddr>)>(id)).filter(|x| now - x.0 < 10.0) {
                        Some(x) => x.1,
                        None => {
                            let v = crate::remote::addresses();
                            ui.data_mut(|d| d.insert_temp(id, (now, v.clone())));
                            v
                        }
                    }
                };
                card(&p).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let url = ip.first().map(|i| format!("https://{i}:{}/", r.port));
                        if let Some(u) = &url {
                            qr(ui, u);
                        }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            match &url {
                                Some(u) => {
                                    text(ui, "1. On the same network, scan the code or open:", 14.5, p.text);
                                    ui.add(Label::new(RichText::new(u).monospace().size(16.0).color(p.accent)).selectable(true));
                                    for x in &ip[1..] {
                                        text(ui, format!("or https://{x}:{}/", r.port), 13.0, p.dim);
                                    }
                                }
                                None => drop(text(ui, "This computer isn't connected to a network.", 14.5, p.warn)),
                            }
                            text(ui, "2. The browser warns that it doesn't know this computer. That's expected: choose to continue.", 14.5, p.text);
                            text(ui, "3. Type this code on the phone:", 14.5, p.text);
                            ui.label(RichText::new(&code).family(FontFamily::Monospace).size(38.0).color(p.text));
                            num(ui, format!("{}:{:02} left", left.as_secs() / 60, left.as_secs() % 60), 14.0, p.dim);
                        });
                    });
                });
                text(ui, format!("If the page doesn't open, the firewall may be blocking it. With ufw (Omarchy's default): sudo ufw allow {}/tcp", r.port), 13.5, p.dim);
                CollapsingHeader::new("Check that the connection is private").show(ui, |ui| {
                    ui.label("The browser's certificate details should show this SHA-256 fingerprint. If they differ, someone is in between: don't type the code.");
                    ui.add(Label::new(RichText::new(&r.fingerprint).monospace().size(12.0)).wrap().selectable(true));
                });
                ui.ctx().request_repaint_after_secs(0.5);
            }
        }
        ui.add_space(6.0);
        title(ui, t("Paired devices"), 18.0);
        let v = r.devices();
        if v.is_empty() {
            text(ui, "None yet.", 14.0, p.dim);
        }
        for d in &v {
            ui.horizontal_wrapped(|ui| {
                text(ui, ph::DEVICE_MOBILE, 18.0, p.accent);
                ui.label(&d.name);
                text(ui, format!("{} {}", t("Since"), fmt::datetime(d.added)), 13.5, p.dim);
                if ui.button(t("Remove")).clicked() {
                    forget = Some(d.clone());
                }
            });
        }
        if let Some(d) = forget {
            r.forget(&d);
        }
        ui.add_space(6.0);
        text(ui, "Phones get the readings on the Summary page and the names of the busiest programs. Traffic is encrypted and goes straight to the phone, over your local network or a VPN such as Tailscale. Other addresses are refused.", 13.5, p.dim);
    });
}

fn qr(ui: &mut Ui, s: &str) {
    let Ok(q) = qrcode::QrCode::new(s) else { return };
    let n = q.width();
    let side = 168.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("QR code for {s}")));
    // Scanners need dark on light with a quiet edge, whatever the theme.
    ui.painter().rect_filled(r, 6.0, Color32::WHITE);
    let k = side / (n + 6) as f32;
    for (i, c) in q.to_colors().into_iter().enumerate() {
        if c == qrcode::Color::Dark {
            let o = r.min + vec2((i % n + 3) as f32 * k, (i / n + 3) as f32 * k);
            ui.painter().rect_filled(Rect::from_min_size(o, Vec2::splat(k + 0.3)), 0.0, Color32::BLACK);
        }
    }
}
