//! Top-level `eframe::App` state, embedded Tokio runtime, architectural shell,
//! persistent top command bar, and global `Ctrl+K` Command Palette.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, Order, Sense, Stroke,
    Vec2, pos2, vec2,
};
use localforge_core::{AuditOutcome, PermissionTier, TunnelConfig, TunnelKind};
use localforge_server::{
    BridgeController, BridgePhase, BridgeSnapshot, ProbeResult, ToolCheck, probe_mcp_endpoint,
    run_toolchain_doctor,
};
use localforge_ui::{
    BRAND_BLUE, Icon, Palette, TextRole, ThemeMode, Tone, apply_theme, command_row,
    command_trigger_pill, divider, install_fonts, kbd_chip, nav_item, radius, space, status_chip,
    status_dot,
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
    /// Live searchable Master-Detail audit trail of every agent tool invocation.
    Activity,
    /// Active MCP sessions and authorized OAuth 2.1 clients.
    Clients,
    /// Tunnel, server ports, theme, and local toolchain doctor.
    Settings,
}

impl NavTab {
    /// Returns the human-readable title and vector icon for this screen.
    pub const fn meta(self) -> (&'static str, Icon) {
        match self {
            Self::Overview => ("Overview", Icon::Overview),
            Self::Approvals => ("Approvals", Icon::Shield),
            Self::Repositories => ("Repositories", Icon::Folder),
            Self::Activity => ("Activity", Icon::Activity),
            Self::Clients => ("Clients & Auth", Icon::Link),
            Self::Settings => ("Settings & Doctor", Icon::Settings),
        }
    }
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

/// Command identifiers executed from the `Ctrl+K` Command Palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandId {
    GoTab(NavTab),
    CopyMcpUrl,
    PairGemini,
    PairClaude,
    PairChatGpt,
    TestConnection,
    OpenAddRepo,
    RotatePairingCode,
    ToggleBridge,
    ToggleTheme,
    RunDoctor,
}

#[derive(Debug, Clone, Copy)]
struct CommandSpec {
    id: CommandId,
    icon: Icon,
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
    shortcut: Option<&'static str>,
}

const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: CommandId::PairGemini,
        icon: Icon::Sparkle,
        title: "Connect to Gemini (1-Click Auto-Pair)",
        subtitle: "Copy MCP URL, open 90s auto-pairing, and launch Gemini Connectors",
        keywords: "gemini google connect pair auto mcp",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::CopyMcpUrl,
        icon: Icon::Copy,
        title: "Copy MCP Endpoint URL",
        subtitle: "Copy the live public HTTPS or local MCP URL to clipboard",
        keywords: "copy url endpoint mcp tunnel",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::TestConnection,
        icon: Icon::Activity,
        title: "Test Live MCP Connection",
        subtitle: "Run an end-to-end initialize + tools/list health probe",
        keywords: "test probe ping health check connection",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::OpenAddRepo,
        icon: Icon::Plus,
        title: "Add Local Repository",
        subtitle: "Register a sandboxed project folder for AI agents",
        keywords: "add repo folder workspace register",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::PairClaude,
        icon: Icon::ExternalLink,
        title: "Connect to Claude",
        subtitle: "Copy MCP URL and open Claude Connectors settings",
        keywords: "claude anthropic connect pair",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::PairChatGpt,
        icon: Icon::ExternalLink,
        title: "Connect to ChatGPT",
        subtitle: "Copy MCP URL and open ChatGPT Connectors settings",
        keywords: "chatgpt openai connect pair",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::ToggleBridge,
        icon: Icon::Refresh,
        title: "Start / Stop LocalForge Bridge",
        subtitle: "Toggle the embedded MCP server and HTTPS tunnel",
        keywords: "start stop bridge tunnel server power",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::RotatePairingCode,
        icon: Icon::Refresh,
        title: "Rotate Fallback OAuth Pairing Code",
        subtitle: "Generate a fresh FORGE-XXXX-XXXX pairing code",
        keywords: "rotate code pairing oauth security",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::ToggleTheme,
        icon: Icon::Sun,
        title: "Toggle Obsidian Dark / Alabaster Light Theme",
        subtitle: "Switch between dark and daylight appearance immediately",
        keywords: "theme dark light appearance mode color",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::RunDoctor,
        icon: Icon::Tools,
        title: "Re-run Toolchain Doctor",
        subtitle: "Verify git, gh, cloudflared, and tailscale availability",
        keywords: "doctor check tools git gh cloudflared tailscale",
        shortcut: None,
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Overview),
        icon: Icon::Overview,
        title: "Go to Overview",
        subtitle: "Hero connection banner, KPIs, and Quick Connect",
        keywords: "overview home dashboard",
        shortcut: Some("1"),
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Approvals),
        icon: Icon::Shield,
        title: "Go to Approvals",
        subtitle: "Review pending mutating agent tool calls",
        keywords: "approvals security writes review",
        shortcut: Some("2"),
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Repositories),
        icon: Icon::Folder,
        title: "Go to Repositories",
        subtitle: "Manage local folders, tiers, and safety toggles",
        keywords: "repositories repos folders permissions",
        shortcut: Some("3"),
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Activity),
        icon: Icon::Activity,
        title: "Go to Activity Inspector",
        subtitle: "Filter and inspect live agent tool calls",
        keywords: "activity logs audit inspector history",
        shortcut: Some("4"),
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Clients),
        icon: Icon::Link,
        title: "Go to Clients & Auth",
        subtitle: "Inspect or revoke authorized OAuth clients and sessions",
        keywords: "clients auth oauth sessions revoke",
        shortcut: Some("5"),
    },
    CommandSpec {
        id: CommandId::GoTab(NavTab::Settings),
        icon: Icon::Settings,
        title: "Go to Settings & Doctor",
        subtitle: "Configure tunnel provider, ports, and CLI health",
        keywords: "settings config tunnel ports doctor",
        shortcut: Some("6"),
    },
];

/// Main `LocalForge` desktop application implementing [`eframe::App`].
#[allow(clippy::struct_excessive_bools)]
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
    /// Currently selected audit event ID for the Master-Detail Event Inspector.
    pub selected_audit_id: Option<String>,
    /// Draft inputs for Settings.
    pub settings: SettingsDraft,
    /// Active Quick Connect sub-tab on Overview.
    pub connect_tab: ConnectTab,
    /// Whether manual OAuth Client ID & Secret are expanded.
    pub show_manual_oauth: bool,
    /// Whether the `Ctrl+K` Command Palette overlay is currently open.
    pub palette_open: bool,
    /// Live search query inside the Command Palette.
    pub palette_query: String,
    /// Highlighted row index inside the filtered Command Palette results.
    pub palette_selected: usize,
    /// Whether the Command Palette text field should grab focus on this frame.
    palette_focus_pending: bool,
    /// Latest live end-to-end MCP endpoint probe result.
    pub probe_result: Arc<Mutex<Option<ProbeResult>>>,
    /// Cached toolchain doctor checks populated asynchronously.
    pub doctor_results: Arc<Mutex<Vec<ToolCheck>>>,
    /// Pending approval IDs already surfaced via OS window-attention notification.
    pub seen_approval_ids: HashSet<String>,
    /// Per-approval draft feedback notes entered by the local owner.
    pub approval_notes: HashMap<String, String>,
    /// Toast messages queued by background async tasks (e.g. Git worktree operations).
    pub async_notice: Arc<Mutex<Option<(String, Tone)>>>,
    /// Currently visible toast message.
    pub toast: Option<Toast>,
}

impl LocalForgeApp {
    /// Initializes native fonts, loads `config.toml`, launches the background
    /// bridge automatically, and configures the initial **Obsidian Slate** theme.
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
            selected_audit_id: None,
            settings,
            connect_tab: ConnectTab::WebChat,
            show_manual_oauth: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus_pending: false,
            probe_result: Arc::new(Mutex::new(None)),
            doctor_results,
            seen_approval_ids: HashSet::new(),
            approval_notes: HashMap::new(),
            async_notice: Arc::new(Mutex::new(None)),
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

    /// Opens the floating `Ctrl+K` Command Palette and primes input focus.
    pub fn open_command_palette(&mut self) {
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_focus_pending = true;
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

    /// Spawns an isolated Git worktree `<repo>--wt-<slug>` asynchronously.
    pub fn spawn_create_worktree(&mut self, ctx: &egui::Context, repo: String) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let slug = format!("agent-{:04x}", secs & 0xffff);
        let ctrl = self.controller.clone();
        let notice = Arc::clone(&self.async_notice);
        let repaint = ctx.clone();
        self.show_toast(
            format!("Creating isolated worktree for '{repo}'…"),
            Tone::Primary,
        );
        self.runtime.spawn(async move {
            let outcome = match ctrl.create_worktree(&repo, &slug).await {
                Ok(alias) => (
                    format!("Created isolated worktree '{alias}'"),
                    Tone::Success,
                ),
                Err(err) => (format!("Worktree error: {err}"), Tone::Danger),
            };
            if let Ok(mut guard) = notice.lock() {
                *guard = Some(outcome);
            }
            repaint.request_repaint();
        });
    }

    /// Removes a managed isolated Git worktree `<parent_repo>--wt-<slug>` asynchronously.
    pub fn spawn_remove_worktree(
        &mut self,
        ctx: &egui::Context,
        parent_repo: String,
        slug: String,
    ) {
        let ctrl = self.controller.clone();
        let notice = Arc::clone(&self.async_notice);
        let repaint = ctx.clone();
        self.show_toast(
            format!("Removing worktree '{parent_repo}--wt-{slug}'…"),
            Tone::Warning,
        );
        self.runtime.spawn(async move {
            let outcome = match ctrl.remove_worktree(&parent_repo, &slug).await {
                Ok(()) => (
                    format!("Discarded worktree '{parent_repo}--wt-{slug}'"),
                    Tone::Success,
                ),
                Err(err) => (format!("Remove worktree error: {err}"), Tone::Danger),
            };
            if let Ok(mut guard) = notice.lock() {
                *guard = Some(outcome);
            }
            repaint.request_repaint();
        });
    }

    /// Copies the live MCP URL, opens the 90-second one-shot OAuth auto-pairing window,
    /// and launches the target cloud AI provider's connector settings in the default browser.
    pub fn launch_one_click_pair(
        &mut self,
        ctx: &egui::Context,
        mcp_url: &str,
        provider_name: &str,
        provider_url: &str,
    ) {
        ctx.copy_text(mcp_url.to_owned());
        self.controller.open_pairing_window(90);
        ctx.open_url(egui::OpenUrl::new_tab(provider_url));
        self.show_toast(
            format!("URL copied & 90s Auto-Pairing opened — paste into {provider_name}!"),
            Tone::Success,
        );
    }

    /// Persists settings from [`Self::settings`] and optionally restarts the bridge.
    pub fn apply_settings(&mut self, ctx: &egui::Context, restart: bool) {
        let Ok(mcp_port) = self.settings.mcp_port.trim().parse::<u16>() else {
            self.show_toast("Invalid MCP port number", Tone::Danger);
            return;
        };
        if mcp_port == 0 {
            self.show_toast("MCP port must be between 1 and 65535", Tone::Danger);
            return;
        }
        let Ok(dashboard_port) = self.settings.dashboard_port.trim().parse::<u16>() else {
            self.show_toast("Invalid Dashboard port number", Tone::Danger);
            return;
        };
        if dashboard_port == 0 {
            self.show_toast("Dashboard port must be between 1 and 65535", Tone::Danger);
            return;
        }
        if self.settings.dashboard_enabled && mcp_port == dashboard_port {
            self.show_toast(
                "MCP port and Dashboard port must be different",
                Tone::Danger,
            );
            return;
        }
        let Ok(timeout_secs) = self.settings.timeout_secs.trim().parse::<u64>() else {
            self.show_toast("Invalid command timeout", Tone::Danger);
            return;
        };
        if timeout_secs == 0 {
            self.show_toast("Command timeout must be at least 1 second", Tone::Danger);
            return;
        }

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

    fn execute_command(&mut self, ctx: &egui::Context, snap: &BridgeSnapshot, id: CommandId) {
        self.palette_open = false;
        match id {
            CommandId::GoTab(tab) => self.tab = tab,
            CommandId::CopyMcpUrl => {
                ctx.copy_text(snap.mcp_url.clone());
                self.show_toast("Copied MCP Endpoint URL", Tone::Success);
            }
            CommandId::PairGemini => {
                self.launch_one_click_pair(
                    ctx,
                    &snap.mcp_url,
                    "Gemini",
                    "https://gemini.google.com/customize/connectors",
                );
            }
            CommandId::PairClaude => {
                self.launch_one_click_pair(
                    ctx,
                    &snap.mcp_url,
                    "Claude",
                    "https://claude.ai/settings/connectors",
                );
            }
            CommandId::PairChatGpt => {
                self.launch_one_click_pair(
                    ctx,
                    &snap.mcp_url,
                    "ChatGPT",
                    "https://chatgpt.com/#settings/Connectors",
                );
            }
            CommandId::TestConnection => {
                if snap.phase == BridgePhase::Running {
                    self.run_probe(ctx, snap.mcp_url.clone(), snap.bearer_token.clone());
                    self.tab = NavTab::Overview;
                    self.show_toast("Testing live MCP endpoint…", Tone::Primary);
                } else {
                    self.show_toast("Start the bridge first to test the endpoint", Tone::Warning);
                }
            }
            CommandId::OpenAddRepo => {
                self.tab = NavTab::Repositories;
                self.add_repo.open = true;
            }
            CommandId::RotatePairingCode => {
                let _ = self.controller.rotate_pairing_code();
                self.show_toast("Rotated OAuth pairing code", Tone::Primary);
            }
            CommandId::ToggleBridge => match snap.phase {
                BridgePhase::Running => {
                    self.stop_bridge(ctx);
                    self.show_toast("Stopping LocalForge bridge", Tone::Warning);
                }
                BridgePhase::Stopped | BridgePhase::Error(_) => {
                    self.start_bridge(ctx);
                    self.show_toast("Starting LocalForge bridge", Tone::Primary);
                }
                BridgePhase::Starting => {
                    self.show_toast("Bridge is already starting…", Tone::Neutral);
                }
            },
            CommandId::ToggleTheme => {
                self.theme = self.theme.toggled();
                apply_theme(ctx, self.theme.palette());
            }
            CommandId::RunDoctor => {
                self.tab = NavTab::Settings;
                self.refresh_doctor(ctx);
                self.show_toast("Re-checking local toolchain…", Tone::Primary);
            }
        }
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        let toggle_palette = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K));
        if toggle_palette {
            if self.palette_open {
                self.palette_open = false;
            } else {
                self.open_command_palette();
            }
            return;
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if self.palette_open {
                self.palette_open = false;
            } else if self.add_repo.open {
                self.add_repo.open = false;
            } else if self.selected_audit_id.is_some() {
                self.selected_audit_id = None;
            }
            return;
        }

        // Single-key tab navigation (1–6) when no text input is focused and palette is closed.
        if !self.palette_open && !ctx.wants_keyboard_input() {
            let tab_jump = ctx.input(|i| {
                if i.modifiers.any() {
                    return None;
                }
                if i.key_pressed(Key::Num1) {
                    Some(NavTab::Overview)
                } else if i.key_pressed(Key::Num2) {
                    Some(NavTab::Approvals)
                } else if i.key_pressed(Key::Num3) {
                    Some(NavTab::Repositories)
                } else if i.key_pressed(Key::Num4) {
                    Some(NavTab::Activity)
                } else if i.key_pressed(Key::Num5) {
                    Some(NavTab::Clients)
                } else if i.key_pressed(Key::Num6) {
                    Some(NavTab::Settings)
                } else {
                    None
                }
            });
            if let Some(target) = tab_jump {
                self.tab = target;
            }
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
                    .inner_margin(Margin::symmetric(14, 16)),
            )
            .show(ctx, |ui| {
                // Brand identity header
                ui.horizontal(|ui| {
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    ui.painter().rect_filled(
                        badge_rect,
                        CornerRadius::same(radius::WELL),
                        BRAND_BLUE,
                    );
                    Icon::Sparkle.paint(ui.painter(), badge_rect.center(), 18.0, Color32::WHITE);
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
                    Some("1"),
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
                    Some("2"),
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
                    Some("3"),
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
                    Some("4"),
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
                    Some("5"),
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
                    Some("6"),
                    self.tab == NavTab::Settings,
                )
                .clicked()
                {
                    self.tab = NavTab::Settings;
                }

                // Bottom footer: Theme toggle + top-down Bridge Power Card
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    let (theme_icon, theme_text) = match self.theme {
                        ThemeMode::Dark => (Icon::Sun, "Alabaster Light"),
                        ThemeMode::Light => (Icon::Moon, "Obsidian Dark"),
                    };
                    let desired = vec2(ui.available_width(), 34.0);
                    let (t_rect, t_resp) = ui.allocate_exact_size(desired, Sense::click());
                    let t_resp = t_resp.on_hover_cursor(CursorIcon::PointingHand);
                    let row_bg = if t_resp.hovered() {
                        palette.surface_raised
                    } else {
                        Color32::TRANSPARENT
                    };
                    let label_color = if t_resp.hovered() {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    let painter = ui.painter();
                    painter.rect_filled(t_rect, CornerRadius::same(radius::CONTROL), row_bg);
                    theme_icon.paint(
                        painter,
                        pos2(t_rect.left() + 18.0, t_rect.center().y),
                        15.0,
                        label_color,
                    );
                    painter.text(
                        pos2(t_rect.left() + 34.0, t_rect.center().y),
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

                    Frame::NONE
                        .fill(palette.surface_sunken)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(radius::CARD - 2))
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
                                            palette.danger.gamma_multiply(0.42),
                                        ))
                                        .corner_radius(CornerRadius::same(radius::CONTROL))
                                        .min_size(vec2(full_w, 34.0));
                                        if ui
                                            .add(btn)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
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
                                        .corner_radius(CornerRadius::same(radius::CONTROL))
                                        .min_size(vec2(full_w, 34.0));
                                        let _ = ui.add_enabled(false, btn);
                                    }
                                    BridgePhase::Stopped | BridgePhase::Error(_) => {
                                        let btn = egui::Button::new(
                                            TextRole::LabelStrong
                                                .text("Start Bridge")
                                                .color(palette.on_primary),
                                        )
                                        .fill(palette.primary)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(radius::CONTROL))
                                        .min_size(vec2(full_w, 34.0));
                                        if ui
                                            .add(btn)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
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

    fn render_top_bar(&mut self, ctx: &egui::Context, palette: Palette, snap: &BridgeSnapshot) {
        egui::TopBottomPanel::top("localforge_topbar")
            .exact_height(52.0)
            .frame(
                Frame::NONE
                    .fill(palette.surface)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::symmetric(24, 10)),
            )
            .show(ctx, |ui| {
                let (title, icon) = self.tab.meta();
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    icon.paint(ui.painter(), icon_rect.center(), 15.0, palette.primary);
                    ui.label(TextRole::Section.text(title).color(palette.text));

                    if ui.available_width() > 380.0 {
                        ui.add_space(6.0);
                        let (pill_text, pill_tone) = match &snap.phase {
                            BridgePhase::Running if snap.mcp_url.starts_with("https://") => {
                                ("HTTPS LIVE", Tone::Success)
                            }
                            BridgePhase::Running => ("LOCAL LIVE", Tone::Primary),
                            BridgePhase::Starting => ("STARTING", Tone::Warning),
                            BridgePhase::Stopped => ("OFFLINE", Tone::Neutral),
                            BridgePhase::Error(_) => ("ERROR", Tone::Danger),
                        };
                        status_chip(ui, palette, pill_text, pill_tone);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let pill_w = if ui.available_width() >= 280.0 {
                            240.0
                        } else {
                            164.0
                        };
                        if command_trigger_pill(ui, palette, pill_w).clicked() {
                            self.open_command_palette();
                        }
                    });
                });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_command_palette(
        &mut self,
        ctx: &egui::Context,
        palette: Palette,
        snap: &BridgeSnapshot,
    ) {
        if !self.palette_open {
            return;
        }

        let screen = ctx.screen_rect();

        // Translucent backdrop scrim dismissing on click outside the sheet.
        egui::Area::new(egui::Id::new("localforge_cmd_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::ZERO, palette.scrim);
                if resp.clicked() {
                    self.palette_open = false;
                }
            });

        let needle = self.palette_query.trim().to_ascii_lowercase();
        let filtered: Vec<&CommandSpec> = COMMANDS
            .iter()
            .filter(|cmd| {
                needle.is_empty()
                    || cmd.title.to_ascii_lowercase().contains(&needle)
                    || cmd.subtitle.to_ascii_lowercase().contains(&needle)
                    || cmd.keywords.contains(&needle)
            })
            .collect();

        if filtered.is_empty() {
            self.palette_selected = 0;
        } else if self.palette_selected >= filtered.len() {
            self.palette_selected = filtered.len() - 1;
        }

        // Keyboard navigation inside the open Command Palette.
        let mut trigger_selected = false;
        if !filtered.is_empty() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                self.palette_selected = (self.palette_selected + 1) % filtered.len();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
                self.palette_selected = if self.palette_selected == 0 {
                    filtered.len() - 1
                } else {
                    self.palette_selected - 1
                };
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                trigger_selected = true;
            }
        }

        let mut executed: Option<CommandId> = if trigger_selected {
            filtered.get(self.palette_selected).map(|c| c.id)
        } else {
            None
        };

        let modal_w = (screen.width() - 48.0).clamp(320.0, 560.0);
        let modal_x = (screen.width() - modal_w).mul_add(0.5, screen.left());
        let modal_y = (screen.top() + 72.0).min(screen.bottom() - 260.0).max(20.0);

        egui::Area::new(egui::Id::new("localforge_cmd_palette"))
            .order(Order::Foreground)
            .fixed_pos(pos2(modal_x, modal_y))
            .show(ctx, |ui| {
                let prepared = Frame::NONE
                    .fill(palette.surface_overlay)
                    .stroke(Stroke::new(1.0_f32, palette.border_strong))
                    .corner_radius(CornerRadius::same(radius::SHEET))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_width(modal_w - 28.0);
                        ui.set_max_width(modal_w - 28.0);

                        // Search bar row
                        ui.horizontal(|ui| {
                            let (sr, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            Icon::Search.paint(ui.painter(), sr.center(), 15.0, palette.primary);

                            let input_w = (ui.available_width() - 48.0).max(160.0);
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut self.palette_query)
                                    .frame(false)
                                    .hint_text("Type a command or jump to a screen…")
                                    .font(TextRole::Body.font())
                                    .desired_width(input_w),
                            );
                            if self.palette_focus_pending {
                                edit.request_focus();
                                self.palette_focus_pending = false;
                            }
                            if edit.changed() {
                                self.palette_selected = 0;
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                kbd_chip(ui, palette, "Esc");
                            });
                        });

                        ui.add_space(space::SM);
                        divider(ui, palette);
                        ui.add_space(space::SM);

                        egui::ScrollArea::vertical()
                            .max_height((screen.height() * 0.52).clamp(180.0, 380.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if filtered.is_empty() {
                                    ui.add_space(space::MD);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            TextRole::BodySmall
                                                .text("No matching commands")
                                                .color(palette.text_muted),
                                        );
                                    });
                                    ui.add_space(space::MD);
                                } else {
                                    for (idx, cmd) in filtered.iter().enumerate() {
                                        let resp = command_row(
                                            ui,
                                            palette,
                                            cmd.icon,
                                            cmd.title,
                                            cmd.subtitle,
                                            cmd.shortcut,
                                            idx == self.palette_selected,
                                        );
                                        if resp.hovered() {
                                            self.palette_selected = idx;
                                        }
                                        if resp.clicked() {
                                            executed = Some(cmd.id);
                                        }
                                        ui.add_space(2.0);
                                    }
                                }
                            });

                        ui.add_space(space::SM);
                        divider(ui, palette);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                TextRole::Caption
                                    .text("Up/Down navigate  ·  Enter run  ·  1–6 quick jump")
                                    .color(palette.text_faint),
                            );
                        });
                    });

                let rect = prepared.response.rect;
                let inset = f32::from(radius::SHEET);
                if rect.width() > inset * 2.0 {
                    ui.painter().line_segment(
                        [
                            pos2(rect.left() + inset, rect.top() + 1.0),
                            pos2(rect.right() - inset, rect.top() + 1.0),
                        ],
                        Stroke::new(1.0_f32, palette.specular_top),
                    );
                }
            });

        if let Some(cmd_id) = executed {
            self.execute_command(ctx, snap, cmd_id);
        }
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
            .order(Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-22.0, -22.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, fg))
                    .corner_radius(CornerRadius::same(radius::WELL))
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

        self.handle_keyboard_shortcuts(ctx);

        let palette = self.theme.palette();
        let snap = self.controller.snapshot();

        if let Some((msg, tone)) = self.async_notice.lock().ok().and_then(|mut g| g.take()) {
            self.show_toast(msg, tone);
        }

        // Request OS taskbar/dock user attention whenever new pending approvals arrive.
        let active_ids: HashSet<String> = snap
            .pending_approvals
            .iter()
            .map(|a| a.id.to_string())
            .collect();
        self.seen_approval_ids.retain(|id| active_ids.contains(id));
        self.approval_notes.retain(|id, _| active_ids.contains(id));
        let mut newly_arrived = 0_usize;
        for item in &snap.pending_approvals {
            if self.seen_approval_ids.insert(item.id.to_string()) {
                newly_arrived += 1;
            }
        }
        if newly_arrived > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
            self.show_toast(
                format!("{newly_arrived} new agent action(s) awaiting approval"),
                Tone::Warning,
            );
        }

        self.render_sidebar(ctx, palette, &snap);
        self.render_top_bar(ctx, palette, &snap);

        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(28, 22)),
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
                                            views::repositories(self, ui, ctx, palette, &snap);
                                        }
                                        NavTab::Activity => {
                                            views::activity(self, ui, ctx, palette, &snap);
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

        self.render_command_palette(ctx, palette, &snap);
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
