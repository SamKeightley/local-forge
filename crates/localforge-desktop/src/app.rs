//! Top-level `eframe::App` state, embedded Tokio runtime, and architectural navigation shell.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, CornerRadius, Frame, Layout, Margin, Sense, Stroke, Vec2, vec2};
use localforge_core::{AuditOutcome, PermissionTier, TunnelConfig, TunnelKind};
use localforge_server::{
    BridgeController, BridgePhase, BridgeSnapshot, ProbeResult, ToolCheck, probe_mcp_endpoint,
    run_toolchain_doctor,
};
use localforge_ui::{
    BRAND_BLUE, Icon, Palette, TextRole, ThemeMode, Tone, apply_theme, divider, install_fonts,
    nav_item, space, status_dot,
};

use crate::views;

/// Maximum comfortable reading width for the centered main canvas.
const MAX_CONTENT_WIDTH: f32 = 940.0;

/// Primary navigation sections in the desktop sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    /// Live bridge hero banner, setup checklist, KPIs, and Quick Connect.
    Overview,
    /// Interactive approval queue for mutating agent tool calls.
    Approvals,
    /// Repository registration, segmented permission tiers, and animated safety switches.
    Repositories,
    /// Live searchable audit trail of every agent tool invocation.
    Activity,
    /// Active MCP sessions and authorized OAuth 2.1 clients.
    Clients,
    /// Tunnel, server ports, theme, and local toolchain doctor.
    Settings,
}

/// Quick-Connect mode shown on the Overview screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectTab {
    /// Cloud web chat connectors (Gemini, Claude, `ChatGPT` via OAuth 2.1).
    WebChat,
    /// Gemini CLI / IDE HTTP JSON config.
    CliHttp,
    /// Local stdio JSON config (zero ports).
    Stdio,
}

/// Filter applied to the live activity log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditFilter {
    /// Show all audit events.
    All,
    /// Show only successful actions.
    Success,
    /// Show only policy-denied actions.
    Denied,
    /// Show only failed actions.
    Error,
}

impl AuditFilter {
    /// Returns `true` if `outcome` matches this filter.
    pub const fn matches(self, outcome: AuditOutcome) -> bool {
        match self {
            Self::All => true,
            Self::Success => matches!(outcome, AuditOutcome::Success),
            Self::Denied => matches!(outcome, AuditOutcome::Denied),
            Self::Error => matches!(outcome, AuditOutcome::Error),
        }
    }
}

/// Editable form state for registering a new local repository.
#[derive(Debug, Default)]
pub struct AddRepoForm {
    /// Whether the inline Add Repository drawer is expanded.
    pub open: bool,
    /// Repository alias.
    pub name: String,
    /// Local filesystem directory path.
    pub path: String,
    /// Selected permission tier.
    pub tier: PermissionTier,
    /// Optional human-readable description.
    pub description: String,
}

/// Editable form state for server & tunnel settings.
#[derive(Debug, Clone)]
pub struct SettingsDraft {
    /// Selected tunnel provider kind.
    pub tunnel_kind: TunnelKind,
    /// Optional explicit public HTTPS URL.
    pub public_url: String,
    /// Optional Cloudflare Named Tunnel token.
    pub cloudflare_token: String,
    /// MCP Streamable HTTP port.
    pub mcp_port: String,
    /// Local-only Web Dashboard port.
    pub dashboard_port: String,
    /// Whether the Web Dashboard listener is enabled alongside the desktop app.
    pub dashboard_enabled: bool,
    /// Command timeout in seconds.
    pub timeout_secs: String,
}

/// Ephemeral bottom-right toast banner.
#[derive(Debug, Clone)]
pub struct Toast {
    /// Message text.
    pub message: String,
    /// Semantic tone.
    pub tone: Tone,
    /// Instant after which the toast disappears.
    pub expires_at: Instant,
}

/// Main `LocalForge` desktop application implementing [`eframe::App`].
pub struct LocalForgeApp {
    /// Multi-threaded Tokio runtime hosting the embedded MCP server and tunnel.
    pub runtime: tokio::runtime::Runtime,
    /// Thread-safe bridge controller shared with async background tasks.
    pub controller: BridgeController,
    /// Current light/dark theme mode.
    pub theme: ThemeMode,
    /// Active sidebar tab.
    pub tab: NavTab,
    /// Whether the persistent Bearer token is revealed in plaintext.
    pub reveal_token: bool,
    /// Draft inputs for the Add Repository drawer.
    pub add_repo: AddRepoForm,
    /// Filter for the Activity tab.
    pub audit_filter: AuditFilter,
    /// Search substring for the Activity tab.
    pub audit_search: String,
    /// Draft inputs for Settings.
    pub settings: SettingsDraft,
    /// Active Quick Connect sub-tab on Overview.
    pub connect_tab: ConnectTab,
    /// Whether manual OAuth Client ID & Secret are expanded.
    pub show_manual_oauth: bool,
    /// Latest live end-to-end MCP endpoint probe result.
    pub probe_result: Arc<Mutex<Option<ProbeResult>>>,
    /// Cached toolchain doctor checks populated asynchronously.
    pub doctor_results: Arc<Mutex<Vec<ToolCheck>>>,
    /// Currently visible toast message.
    pub toast: Option<Toast>,
}

impl LocalForgeApp {
    /// Initializes native fonts, loads `config.toml`, launches the background
    /// bridge automatically, and configures the initial Smoked Gunmetal theme.
    ///
    /// # Errors
    ///
    /// Returns an error string if the Tokio runtime or configuration fails to load.
    pub fn new(cc: &eframe::CreationContext<'_>, config_path: PathBuf) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .build()
            .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;

        let controller = BridgeController::load(config_path).map_err(|e| e.to_string())?;
        let snap = controller.snapshot();

        let settings = SettingsDraft {
            tunnel_kind: snap.config.tunnel.kind,
            public_url: snap.config.tunnel.public_url.unwrap_or_default(),
            cloudflare_token: snap.config.tunnel.cloudflare_token.unwrap_or_default(),
            mcp_port: snap.config.server.mcp_port.to_string(),
            dashboard_port: snap.config.server.dashboard_port.to_string(),
            dashboard_enabled: snap.config.server.dashboard_enabled,
            timeout_secs: snap.config.commands.timeout_secs.to_string(),
        };

        install_fonts(&cc.egui_ctx);
        let theme = ThemeMode::Dark;
        apply_theme(&cc.egui_ctx, theme.palette());

        let start_ctrl = controller.clone();
        let ctx_for_start = cc.egui_ctx.clone();
        runtime.spawn(async move {
            start_ctrl.start().await;
            ctx_for_start.request_repaint();
        });

        let doctor_results = Arc::new(Mutex::new(Vec::new()));
        let doc_target = Arc::clone(&doctor_results);
        let ctx_for_doc = cc.egui_ctx.clone();
        runtime.spawn(async move {
            let checks = run_toolchain_doctor().await;
            if let Ok(mut guard) = doc_target.lock() {
                *guard = checks;
            }
            ctx_for_doc.request_repaint();
        });

        Ok(Self {
            runtime,
            controller,
            theme,
            tab: NavTab::Overview,
            reveal_token: false,
            add_repo: AddRepoForm {
                open: false,
                tier: PermissionTier::Dev,
                ..AddRepoForm::default()
            },
            audit_filter: AuditFilter::All,
            audit_search: String::new(),
            settings,
            connect_tab: ConnectTab::WebChat,
            show_manual_oauth: false,
            probe_result: Arc::new(Mutex::new(None)),
            doctor_results,
            toast: None,
        })
    }

    /// Shows a transient status toast in the bottom-right corner.
    pub fn show_toast(&mut self, message: impl Into<String>, tone: Tone) {
        self.toast = Some(Toast {
            message: message.into(),
            tone,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
    }

    /// Spawns an asynchronous bridge start.
    pub fn start_bridge(&self, ctx: &egui::Context) {
        let ctrl = self.controller.clone();
        let repaint = ctx.clone();
        self.runtime.spawn(async move {
            ctrl.start().await;
            repaint.request_repaint();
        });
    }

    /// Spawns an asynchronous bridge stop.
    pub fn stop_bridge(&self, ctx: &egui::Context) {
        let ctrl = self.controller.clone();
        let repaint = ctx.clone();
        self.runtime.spawn(async move {
            ctrl.stop().await;
            repaint.request_repaint();
        });
    }

    /// Runs a live end-to-end `initialize` + `tools/list` probe against the active MCP URL.
    pub fn run_probe(&self, ctx: &egui::Context, mcp_url: String, bearer_token: String) {
        let target = Arc::clone(&self.probe_result);
        let repaint = ctx.clone();
        self.runtime.spawn(async move {
            let result = probe_mcp_endpoint(&mcp_url, &bearer_token).await;
            if let Ok(mut guard) = target.lock() {
                *guard = Some(result);
            }
            repaint.request_repaint();
        });
    }

    /// Re-runs the local CLI toolchain doctor asynchronously.
    pub fn refresh_doctor(&self, ctx: &egui::Context) {
        let target = Arc::clone(&self.doctor_results);
        let repaint = ctx.clone();
        self.runtime.spawn(async move {
            let checks = run_toolchain_doctor().await;
            if let Ok(mut guard) = target.lock() {
                *guard = checks;
            }
            repaint.request_repaint();
        });
    }

    /// Persists settings from [`Self::settings`] and optionally restarts the bridge.
    pub fn apply_settings(&mut self, ctx: &egui::Context, restart: bool) {
        let Ok(mcp_port) = self.settings.mcp_port.trim().parse::<u16>() else {
            self.show_toast("Invalid MCP port number", Tone::Danger);
            return;
        };
        let Ok(dashboard_port) = self.settings.dashboard_port.trim().parse::<u16>() else {
            self.show_toast("Invalid Dashboard port number", Tone::Danger);
            return;
        };
        let Ok(timeout_secs) = self.settings.timeout_secs.trim().parse::<u64>() else {
            self.show_toast("Invalid command timeout", Tone::Danger);
            return;
        };

        let existing = self.controller.snapshot().config.tunnel;
        let tunnel = TunnelConfig {
            kind: self.settings.tunnel_kind,
            public_url: non_empty(&self.settings.public_url),
            cloudflare_token: non_empty(&self.settings.cloudflare_token),
            cloudflared_bin: existing.cloudflared_bin,
            tailscale_bin: existing.tailscale_bin,
        };

        match self.controller.save_tunnel_and_server_settings(
            tunnel,
            mcp_port,
            dashboard_port,
            self.settings.dashboard_enabled,
            timeout_secs,
        ) {
            Ok(()) => {
                if restart {
                    let ctrl = self.controller.clone();
                    let repaint = ctx.clone();
                    self.runtime.spawn(async move {
                        ctrl.stop().await;
                        ctrl.start().await;
                        repaint.request_repaint();
                    });
                    self.show_toast("Settings saved — restarting bridge", Tone::Success);
                } else {
                    self.show_toast("Settings saved to config.toml", Tone::Success);
                }
            }
            Err(err) => self.show_toast(format!("Failed to save settings: {err}"), Tone::Danger),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_sidebar(&mut self, ctx: &egui::Context, palette: Palette, snap: &BridgeSnapshot) {
        egui::SidePanel::left("localforge_sidebar")
            .resizable(false)
            .exact_width(240.0)
            .frame(
                Frame::NONE
                    .fill(palette.surface)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::symmetric(14, 18)),
            )
            .show(ctx, |ui| {
                // Brand mark
                ui.horizontal(|ui| {
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    ui.painter()
                        .rect_filled(badge_rect, CornerRadius::same(10), BRAND_BLUE);
                    Icon::Sparkle.paint(
                        ui.painter(),
                        badge_rect.center(),
                        18.0,
                        egui::Color32::WHITE,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(TextRole::Section.text("LocalForge").color(palette.text));
                        ui.label(
                            TextRole::Caption
                                .text(format!("v{} · MCP Bridge", env!("CARGO_PKG_VERSION")))
                                .color(palette.text_faint),
                        );
                    });
                });

                ui.add_space(space::LG);
                ui.label(
                    TextRole::Caption
                        .text("WORKSPACE")
                        .color(palette.text_faint),
                );
                ui.add_space(6.0);

                if nav_item(
                    ui,
                    palette,
                    Icon::Overview,
                    "Overview",
                    None,
                    self.tab == NavTab::Overview,
                )
                .clicked()
                {
                    self.tab = NavTab::Overview;
                }
                ui.add_space(3.0);
                if nav_item(
                    ui,
                    palette,
                    Icon::Shield,
                    "Approvals",
                    Some((snap.pending_approvals.len(), Tone::Warning)),
                    self.tab == NavTab::Approvals,
                )
                .clicked()
                {
                    self.tab = NavTab::Approvals;
                }
                ui.add_space(3.0);
                if nav_item(
                    ui,
                    palette,
                    Icon::Folder,
                    "Repositories",
                    Some((snap.repos.len(), Tone::Primary)),
                    self.tab == NavTab::Repositories,
                )
                .clicked()
                {
                    self.tab = NavTab::Repositories;
                }
                ui.add_space(3.0);
                if nav_item(
                    ui,
                    palette,
                    Icon::Activity,
                    "Activity",
                    None,
                    self.tab == NavTab::Activity,
                )
                .clicked()
                {
                    self.tab = NavTab::Activity;
                }

                ui.add_space(space::MD);
                ui.label(TextRole::Caption.text("SYSTEM").color(palette.text_faint));
                ui.add_space(6.0);

                let connected = snap.sessions.len() + snap.oauth_clients.len();
                if nav_item(
                    ui,
                    palette,
                    Icon::Link,
                    "Clients & Auth",
                    Some((connected, Tone::Success)),
                    self.tab == NavTab::Clients,
                )
                .clicked()
                {
                    self.tab = NavTab::Clients;
                }
                ui.add_space(3.0);
                if nav_item(
                    ui,
                    palette,
                    Icon::Settings,
                    "Settings & Doctor",
                    None,
                    self.tab == NavTab::Settings,
                )
                .clicked()
                {
                    self.tab = NavTab::Settings;
                }

                // Bottom footer: compact Bridge Power Card + Theme toggle
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    // Theme row (painted directly so hovering text never blocks clicks)
                    let (theme_icon, theme_text) = match self.theme {
                        ThemeMode::Dark => (Icon::Sun, "Light Appearance"),
                        ThemeMode::Light => (Icon::Moon, "Dark Appearance"),
                    };
                    let desired = vec2(ui.available_width(), 34.0);
                    let (t_rect, t_resp) = ui.allocate_exact_size(desired, Sense::click());
                    let t_resp = t_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let row_bg = if t_resp.hovered() {
                        palette.surface_raised
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let label_color = if t_resp.hovered() {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    let painter = ui.painter();
                    painter.rect_filled(t_rect, CornerRadius::same(8), row_bg);
                    theme_icon.paint(
                        painter,
                        egui::pos2(t_rect.left() + 18.0, t_rect.center().y),
                        15.0,
                        label_color,
                    );
                    painter.text(
                        egui::pos2(t_rect.left() + 34.0, t_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        theme_text,
                        TextRole::BodySmall.font(),
                        label_color,
                    );
                    if t_resp.clicked() {
                        self.theme = self.theme.toggled();
                        apply_theme(ctx, self.theme.palette());
                    }

                    ui.add_space(space::SM);
                    divider(ui, palette);
                    ui.add_space(space::SM);

                    // Compact Bridge Status & Power Card (top-down layout so ONLINE sits at top)
                    Frame::NONE
                        .fill(palette.surface_sunken)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                let (phase_label, phase_tone) = match &snap.phase {
                                    BridgePhase::Running => ("ONLINE", Tone::Success),
                                    BridgePhase::Starting => ("STARTING…", Tone::Warning),
                                    BridgePhase::Stopped => ("OFFLINE", Tone::Neutral),
                                    BridgePhase::Error(_) => ("ERROR", Tone::Danger),
                                };
                                status_dot(ui, palette, phase_tone, phase_label);
                                ui.add_space(4.0);
                                ui.label(
                                    TextRole::MonoSmall
                                        .text(snap.tunnel_kind.to_string())
                                        .color(palette.text_muted),
                                );
                                ui.add_space(space::SM);
                                let full_w = ui.available_width();
                                match snap.phase {
                                    BridgePhase::Running => {
                                        let btn = egui::Button::new(
                                            TextRole::LabelStrong
                                                .text("Stop Bridge")
                                                .color(palette.danger),
                                        )
                                        .fill(palette.danger_soft)
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            palette.danger.gamma_multiply(0.45),
                                        ))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(full_w, 34.0));
                                        if ui.add(btn).clicked() {
                                            self.stop_bridge(ctx);
                                            self.show_toast(
                                                "Stopping LocalForge bridge",
                                                Tone::Warning,
                                            );
                                        }
                                    }
                                    BridgePhase::Starting => {
                                        let btn = egui::Button::new(
                                            TextRole::BodySmall
                                                .text("Negotiating…")
                                                .color(palette.text_muted),
                                        )
                                        .fill(palette.surface_raised)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(full_w, 34.0));
                                        let _ = ui.add(btn);
                                    }
                                    BridgePhase::Stopped | BridgePhase::Error(_) => {
                                        let btn = egui::Button::new(
                                            TextRole::LabelStrong
                                                .text("Start Bridge")
                                                .color(palette.on_primary),
                                        )
                                        .fill(palette.primary)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(full_w, 34.0));
                                        if ui.add(btn).clicked() {
                                            self.start_bridge(ctx);
                                            self.show_toast(
                                                "Starting LocalForge bridge",
                                                Tone::Primary,
                                            );
                                        }
                                    }
                                }
                            });
                        });
                });
            });
    }

    fn render_toast(&mut self, ctx: &egui::Context, palette: Palette) {
        let Some(toast) = &self.toast else {
            return;
        };
        if Instant::now() >= toast.expires_at {
            self.toast = None;
            return;
        }
        let (fg, bg) = toast.tone.colors(palette);
        egui::Area::new(egui::Id::new("localforge_toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-22.0, -22.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, fg))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(TextRole::LabelStrong.text(&toast.message).color(fg));
                    });
            });
    }
}

impl eframe::App for LocalForgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(250));

        let palette = self.theme.palette();
        let snap = self.controller.snapshot();

        self.render_sidebar(ctx, palette, &snap);

        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(28, 24)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        let width = avail.clamp(320.0, MAX_CONTENT_WIDTH);
                        let left_pad = ((avail - width) * 0.5).max(0.0);

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if left_pad > 0.0 {
                                ui.add_space(left_pad);
                            }
                            ui.allocate_ui_with_layout(
                                vec2(width, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_min_width(width);
                                    ui.set_max_width(width);
                                    match self.tab {
                                        NavTab::Overview => {
                                            views::overview(self, ui, ctx, palette, &snap);
                                        }
                                        NavTab::Approvals => {
                                            views::approvals(self, ui, palette, &snap);
                                        }
                                        NavTab::Repositories => {
                                            views::repositories(self, ui, palette, &snap);
                                        }
                                        NavTab::Activity => {
                                            views::activity(self, ui, palette, &snap);
                                        }
                                        NavTab::Clients => {
                                            views::clients(self, ui, palette, &snap);
                                        }
                                        NavTab::Settings => {
                                            views::settings(self, ui, ctx, palette, &snap);
                                        }
                                    }
                                    ui.add_space(space::XL);
                                },
                            );
                        });
                    });
            });

        self.render_toast(ctx, palette);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.runtime.block_on(self.controller.stop());
    }
}

fn non_empty(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
