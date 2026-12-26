//! **Repositories** screen: progressive-disclosure Add drawer, 1-click segmented tier
//! selector, animated safety switches, and 1-click Isolated Git Worktrees.

use std::path::PathBuf;

use egui::{Align, CornerRadius, Frame, Layout, Sense, Ui, Vec2};
use localforge_core::PermissionTier;
use localforge_server::BridgeSnapshot;
use localforge_ui::{
    Icon, Palette, TextRole, Tone, card, danger_button, divider, empty_state, page_header,
    primary_button, radius, secondary_button, section_header, segmented_control, space,
    status_chip, toggle_switch,
};

use super::{clean_display_path, derive_alias};
use crate::app::LocalForgeApp;

/// Renders the **Repositories** tab.
#[allow(clippy::too_many_lines)]
pub fn repositories(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    snap: &BridgeSnapshot,
) {
    if ui.available_width() < 560.0 {
        page_header(
            ui,
            palette,
            "Repositories",
            "Sandboxed local folders exposed to connected agents. Changes apply instantly.",
        );
        ui.add_space(space::SM);
        let label = if app.add_repo.open {
            "Close Form"
        } else {
            "+ Add Repository"
        };
        let clicked = if app.add_repo.open {
            secondary_button(ui, palette, label).clicked()
        } else {
            primary_button(ui, palette, label).clicked()
        };
        if clicked {
            app.add_repo.open = !app.add_repo.open;
        }
    } else {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 168.0).max(200.0));
                page_header(
                    ui,
                    palette,
                    "Repositories",
                    "Sandboxed local folders exposed to connected agents. Changes apply instantly.",
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if app.add_repo.open {
                    "Close Form"
                } else {
                    "+ Add Repository"
                };
                let clicked = if app.add_repo.open {
                    secondary_button(ui, palette, label).clicked()
                } else {
                    primary_button(ui, palette, label).clicked()
                };
                if clicked {
                    app.add_repo.open = !app.add_repo.open;
                }
            });
        });
    }

    ui.add_space(space::LG);

    if app.add_repo.open {
        render_add_repo_drawer(app, ui, palette);
        ui.add_space(space::CARD_GAP);
    }

    if snap.repos.is_empty() {
        empty_state(
            ui,
            palette,
            Icon::Folder,
            "No repositories registered yet",
            "Add your first local code folder so connected cloud agents can inspect code, run tests, and work with Git.",
            |ui| {
                if primary_button(ui, palette, "Browse & Add Folder…").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    let alias = derive_alias(&folder);
                    match app
                        .controller
                        .add_repo(alias.clone(), folder, PermissionTier::Dev, None)
                    {
                        Ok(_) => {
                            app.show_toast(format!("Added '{alias}' (dev tier)"), Tone::Success);
                        }
                        Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                    }
                }
            },
        );
        return;
    }

    for repo in &snap.repos {
        let managed_wt = repo
            .name
            .split_once("--wt-")
            .map(|(p, s)| (p.to_owned(), s.to_owned()));

        card(ui, palette, |ui| {
            let narrow = ui.available_width() < 600.0;
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                let _ = Frame::NONE;
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(radius::WELL),
                    if repo.enabled {
                        palette.primary_soft
                    } else {
                        palette.surface_sunken
                    },
                );
                Icon::Folder.paint(
                    ui.painter(),
                    icon_rect.center(),
                    18.0,
                    if repo.enabled {
                        palette.primary
                    } else {
                        palette.text_faint
                    },
                );
                ui.add_space(6.0);

                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(TextRole::Section.text(&repo.name).color(palette.text));
                        if managed_wt.is_some() {
                            status_chip(ui, palette, "ISOLATED WORKTREE", Tone::Primary);
                        }
                        if !repo.enabled {
                            status_chip(ui, palette, "PAUSED", Tone::Danger);
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            TextRole::MonoSmall
                                .text(clean_display_path(&repo.path))
                                .color(palette.text_muted),
                        )
                        .wrap(),
                    );
                });

                if !narrow {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut tier = repo.tier;
                        if segmented_control(
                            ui,
                            palette,
                            &mut tier,
                            &[
                                (PermissionTier::ReadOnly, "Read-Only"),
                                (PermissionTier::Dev, "Dev"),
                                (PermissionTier::Full, "Full"),
                            ],
                        ) {
                            match app.controller.update_repo(
                                &repo.name,
                                None,
                                Some(tier),
                                None,
                                None,
                            ) {
                                Ok(_) => app
                                    .show_toast(format!("{} -> {tier}", repo.name), Tone::Primary),
                                Err(err) => app.show_toast(
                                    format!("Failed updating tier: {err}"),
                                    Tone::Danger,
                                ),
                            }
                        }
                    });
                }
            });

            if narrow {
                ui.add_space(space::SM);
                let mut tier = repo.tier;
                if segmented_control(
                    ui,
                    palette,
                    &mut tier,
                    &[
                        (PermissionTier::ReadOnly, "Read-Only"),
                        (PermissionTier::Dev, "Dev"),
                        (PermissionTier::Full, "Full"),
                    ],
                ) {
                    match app
                        .controller
                        .update_repo(&repo.name, None, Some(tier), None, None)
                    {
                        Ok(_) => app.show_toast(format!("{} -> {tier}", repo.name), Tone::Primary),
                        Err(err) => {
                            app.show_toast(format!("Failed updating tier: {err}"), Tone::Danger);
                        }
                    }
                }
            }

            ui.add_space(space::MD);
            divider(ui, palette);
            ui.add_space(space::SM);

            let switches_narrow = ui.available_width() < 640.0;
            if switches_narrow {
                ui.horizontal_wrapped(|ui| {
                    repo_safety_switches(app, ui, palette, repo);
                });
                ui.add_space(space::SM);
                ui.horizontal_wrapped(|ui| {
                    render_repo_actions(app, ui, ctx, palette, &repo.name, managed_wt.as_ref());
                });
            } else {
                ui.horizontal(|ui| {
                    repo_safety_switches(app, ui, palette, repo);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        render_repo_actions(app, ui, ctx, palette, &repo.name, managed_wt.as_ref());
                    });
                });
            }
        });
        ui.add_space(space::MD);
    }
}

fn render_repo_actions(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    palette: Palette,
    repo_name: &str,
    managed_wt: Option<&(String, String)>,
) {
    if let Some((parent, slug)) = managed_wt {
        if danger_button(ui, palette, "Discard Worktree").clicked() {
            app.spawn_remove_worktree(ctx, parent.clone(), slug.clone());
        }
    } else {
        if danger_button(ui, palette, "Remove").clicked() {
            remove_repo_with_toast(app, repo_name);
        }
        if secondary_button(ui, palette, "+ Isolate Worktree").clicked() {
            app.spawn_create_worktree(ctx, repo_name.to_owned());
        }
    }
}

#[allow(clippy::too_many_lines)]
fn render_add_repo_drawer(app: &mut LocalForgeApp, ui: &mut Ui, palette: Palette) {
    card(ui, palette, |ui| {
        section_header(
            ui,
            palette,
            "Register Local Repository",
            Some("Pick a folder on your machine and set its permission boundary."),
        );
        ui.add_space(space::MD);

        ui.label(
            TextRole::Caption
                .text("FOLDER PATH")
                .color(palette.text_faint),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let path_w = (ui.available_width() - 108.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.path)
                    .hint_text("D:\\projects\\my-app")
                    .desired_width(path_w),
            );
            if secondary_button(ui, palette, "Browse…").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                if app.add_repo.name.trim().is_empty() {
                    app.add_repo.name = derive_alias(&folder);
                }
                app.add_repo.path = folder.display().to_string();
            }
        });

        ui.add_space(space::MD);
        if ui.available_width() >= 520.0 {
            ui.columns(2, |cols| {
                cols[0].label(TextRole::Caption.text("ALIAS").color(palette.text_faint));
                cols[0].add_space(4.0);
                cols[0].add(
                    egui::TextEdit::singleline(&mut app.add_repo.name)
                        .hint_text("my-app")
                        .desired_width((cols[0].available_width() - 8.0).max(120.0)),
                );

                cols[1].label(
                    TextRole::Caption
                        .text("PERMISSION TIER")
                        .color(palette.text_faint),
                );
                cols[1].add_space(4.0);
                let _ = segmented_control(
                    &mut cols[1],
                    palette,
                    &mut app.add_repo.tier,
                    &[
                        (PermissionTier::ReadOnly, "Read-Only"),
                        (PermissionTier::Dev, "Dev"),
                        (PermissionTier::Full, "Full"),
                    ],
                );
            });
        } else {
            ui.label(TextRole::Caption.text("ALIAS").color(palette.text_faint));
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.name)
                    .hint_text("my-app")
                    .desired_width(ui.available_width()),
            );
            ui.add_space(space::SM);
            ui.label(
                TextRole::Caption
                    .text("PERMISSION TIER")
                    .color(palette.text_faint),
            );
            ui.add_space(4.0);
            let _ = segmented_control(
                ui,
                palette,
                &mut app.add_repo.tier,
                &[
                    (PermissionTier::ReadOnly, "Read-Only"),
                    (PermissionTier::Dev, "Dev"),
                    (PermissionTier::Full, "Full"),
                ],
            );
        }

        ui.add_space(space::SM);
        let tier_help = match app.add_repo.tier {
            PermissionTier::ReadOnly => {
                "Read-Only: inspect files, structural outlines, search code, git status/diff/log, read GitHub PRs & issues."
            }
            PermissionTier::Dev => {
                "Dev: read + surgical file edits, compiler diagnostics, run tests, isolated worktrees, local git commits (blocks push & PR creation)."
            }
            PermissionTier::Full => {
                "Full: complete engineering access including allowlisted commands, git push, and creating GitHub PRs/issues."
            }
        };
        ui.add(
            egui::Label::new(
                TextRole::BodySmall
                    .text(tier_help)
                    .color(palette.text_muted),
            )
            .wrap(),
        );

        ui.add_space(space::MD);
        ui.horizontal(|ui| {
            let desc_w = (ui.available_width() - 144.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.add_repo.description)
                    .hint_text("Optional short description shown to agents")
                    .desired_width(desc_w),
            );
            if primary_button(ui, palette, "Add Repository").clicked() {
                let raw_path = PathBuf::from(app.add_repo.path.trim());
                let alias = if app.add_repo.name.trim().is_empty() {
                    derive_alias(&raw_path)
                } else {
                    app.add_repo.name.trim().to_owned()
                };
                let desc = if app.add_repo.description.trim().is_empty() {
                    None
                } else {
                    Some(app.add_repo.description.trim().to_owned())
                };
                match app
                    .controller
                    .add_repo(alias.clone(), raw_path, app.add_repo.tier, desc)
                {
                    Ok(_) => {
                        app.add_repo.name.clear();
                        app.add_repo.path.clear();
                        app.add_repo.description.clear();
                        app.add_repo.open = false;
                        app.show_toast(format!("Added repository '{alias}'"), Tone::Success);
                    }
                    Err(err) => app.show_toast(err.to_string(), Tone::Danger),
                }
            }
        });
    });
}

fn repo_safety_switches(
    app: &mut LocalForgeApp,
    ui: &mut Ui,
    palette: Palette,
    repo: &localforge_core::RepositoryConfig,
) {
    let mut enabled = repo.enabled;
    if toggle_switch(ui, palette, &mut enabled).changed()
        && let Err(err) = app
            .controller
            .update_repo(&repo.name, Some(enabled), None, None, None)
    {
        app.show_toast(format!("Failed saving repo state: {err}"), Tone::Danger);
    }
    ui.label(TextRole::BodySmall.text("Enabled").color(palette.text));
    ui.add_space(space::MD);

    let mut protect_env = repo.protect_env_files;
    if toggle_switch(ui, palette, &mut protect_env).changed()
        && let Err(err) =
            app.controller
                .update_repo(&repo.name, None, None, Some(protect_env), None)
    {
        app.show_toast(format!("Failed saving .env guard: {err}"), Tone::Danger);
    }
    ui.label(TextRole::BodySmall.text("Protect .env").color(palette.text));
    ui.add_space(space::MD);

    let mut require_approval = repo.require_approval;
    if toggle_switch(ui, palette, &mut require_approval).changed()
        && let Err(err) =
            app.controller
                .update_repo(&repo.name, None, None, None, Some(require_approval))
    {
        app.show_toast(
            format!("Failed saving approval policy: {err}"),
            Tone::Danger,
        );
    }
    ui.label(
        TextRole::BodySmall
            .text("Approve Writes")
            .color(palette.text),
    );
}

fn remove_repo_with_toast(app: &mut LocalForgeApp, name: &str) {
    match app.controller.remove_repo(name) {
        Ok(()) => app.show_toast(format!("Removed '{name}'"), Tone::Warning),
        Err(e) => app.show_toast(e.to_string(), Tone::Danger),
    }
}
