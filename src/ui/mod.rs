use std::sync::Arc;

use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px,
    rgb,
};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

use crate::env_check::{ToolCategory, ToolStatus, check_all_tools};
use crate::mcp_config::{generate_mcp_config_json, resolve_mcp_tools_dir};
use crate::runner::{LogEvent, LogStream, run_mcp_probe};

const BG_APP: u32 = 0x101318;
const BG_SURFACE: u32 = 0x171b23;
const BG_INPUT: u32 = 0x0f1218;
const BG_BUTTON: u32 = 0x222938;
const BG_BUTTON_HOVER: u32 = 0x2d374b;
const BG_ACCENT: u32 = 0x2563eb;
const BG_ACCENT_HOVER: u32 = 0x1d4ed8;
const BORDER_SUBTLE: u32 = 0x272e3b;
const BORDER_FOCUS: u32 = 0x3b82f6;
const TEXT_PRIMARY: u32 = 0xe8edf5;
const TEXT_MUTED: u32 = 0x8e99ad;
const STATUS_OK: u32 = 0x22c55e;
const STATUS_MISSING: u32 = 0xef4444;
const STATUS_OPTIONAL_MISSING: u32 = 0x64748b;
const LOG_SYS: u32 = 0x60a5fa;
const LOG_INFO: u32 = 0x94a3b8;
const LOG_OUT: u32 = 0xdbe3f0;
const LOG_ERR: u32 = 0xf87171;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveInput {
    None,
    HeroName,
    SkinSlot,
}

#[derive(Debug, Clone)]
struct ModuleOption {
    id: &'static str,
    label: &'static str,
    checked: bool,
}

pub struct HarnessApp {
    rt: Arc<Runtime>,
    tools: Vec<ToolStatus>,
    mcp_tools_path: String,
    hero_name: String,
    skin_slot: String,
    active_input: ActiveInput,
    focus_handle: FocusHandle,
    modules: Vec<ModuleOption>,
    logs: Vec<LogEvent>,
    is_running: bool,
    copied_notice: bool,
    show_advanced_tools: bool,
}

fn push_env_summary_logs(logs: &mut Vec<LogEvent>, tools: &[ToolStatus]) {
    let core: Vec<&ToolStatus> = tools
        .iter()
        .filter(|t| t.category == ToolCategory::Core)
        .collect();
    let optional: Vec<&ToolStatus> = tools
        .iter()
        .filter(|t| t.category == ToolCategory::Optional)
        .collect();

    let core_ok = core.iter().filter(|t| t.available).count();
    let core_names = core
        .iter()
        .map(|t| t.name)
        .collect::<Vec<_>>()
        .join(", ");
    if core_ok == core.len() {
        logs.push(LogEvent::system(format!(
            "Core tools ready: {core_ok}/{} ({core_names})",
            core.len()
        )));
    } else {
        let missing = core
            .iter()
            .filter(|t| !t.available)
            .map(|t| t.name)
            .collect::<Vec<_>>()
            .join(", ");
        logs.push(LogEvent::stderr(format!(
            "Core tools missing: {core_ok}/{} (missing: {missing})",
            core.len()
        )));
    }

    let opt_ok = optional.iter().filter(|t| t.available).count();
    logs.push(LogEvent::info(format!(
        "Optional tools: {opt_ok}/{} detected",
        optional.len()
    )));
}

impl HarnessApp {
    pub fn new(rt: Arc<Runtime>, cx: &mut Context<Self>) -> Self {
        let tools = check_all_tools();
        let mcp_tools_path = resolve_mcp_tools_dir().to_string_lossy().into_owned();

        let mut logs = vec![LogEvent::system(format!(
            "Workspace initialized. mcp_tools -> {mcp_tools_path}"
        ))];
        push_env_summary_logs(&mut logs, &tools);

        Self {
            rt,
            tools,
            mcp_tools_path,
            hero_name: "Miya".to_string(),
            skin_slot: "1011".to_string(),
            active_input: ActiveInput::None,
            focus_handle: cx.focus_handle(),
            modules: vec![
                ModuleOption {
                    id: "vfx",
                    label: "VFX / Warna",
                    checked: true,
                },
                ModuleOption {
                    id: "ui",
                    label: "Portrait / UI",
                    checked: true,
                },
                ModuleOption {
                    id: "audio",
                    label: "Audio / VO",
                    checked: false,
                },
                ModuleOption {
                    id: "model",
                    label: "Model 3D",
                    checked: false,
                },
                ModuleOption {
                    id: "anim",
                    label: "Animasi",
                    checked: false,
                },
            ],
            logs,
            is_running: false,
            copied_notice: false,
            show_advanced_tools: false,
        }
    }

    fn refresh_env(&mut self, cx: &mut Context<Self>) {
        self.tools = check_all_tools();
        push_env_summary_logs(&mut self.logs, &self.tools);
        cx.notify();
    }

    fn toggle_advanced_tools(&mut self, cx: &mut Context<Self>) {
        self.show_advanced_tools = !self.show_advanced_tools;
        cx.notify();
    }

    fn copy_mcp_config(&mut self, cx: &mut Context<Self>) {
        match generate_mcp_config_json() {
            Ok(json) => {
                cx.write_to_clipboard(ClipboardItem::new_string(json));
                self.copied_notice = true;
                self.logs
                    .push(LogEvent::system("MCP JSON config copied to clipboard."));
            }
            Err(err) => {
                self.logs
                    .push(LogEvent::stderr(format!("Failed to generate MCP config: {err}")));
            }
        }
        cx.notify();
    }

    fn toggle_module(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(opt) = self.modules.get_mut(idx) {
            opt.checked = !opt.checked;
            cx.notify();
        }
    }

    fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.logs.clear();
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.active_input == ActiveInput::None {
            return;
        }
        let target = match self.active_input {
            ActiveInput::HeroName => &mut self.hero_name,
            ActiveInput::SkinSlot => &mut self.skin_slot,
            ActiveInput::None => return,
        };

        let key = event.keystroke.key.as_str();
        if key == "backspace" {
            target.pop();
            cx.notify();
        } else if key == "escape" || key == "enter" {
            self.active_input = ActiveInput::None;
            cx.notify();
        } else if !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform
            && let Some(ch) = &event.keystroke.key_char
        {
            target.push_str(ch);
            cx.notify();
        }
    }

    fn run_dry_run(&mut self, cx: &mut Context<Self>) {
        if self.is_running {
            self.logs
                .push(LogEvent::system("A process is already running."));
            cx.notify();
            return;
        }

        let hero = self.hero_name.trim().to_string();
        let slot = self.skin_slot.trim().to_string();
        let selected: Vec<&'static str> = self
            .modules
            .iter()
            .filter(|m| m.checked)
            .map(|m| m.label)
            .collect();

        if hero.is_empty() {
            self.logs
                .push(LogEvent::stderr("Hero name cannot be empty."));
            cx.notify();
            return;
        }

        self.is_running = true;
        self.copied_notice = false;
        self.logs.push(LogEvent::system(format!(
            "Dry-run started for hero='{hero}', skin_slot='{slot}', modules={selected:?}"
        )));
        cx.notify();

        let (tx, mut rx) = mpsc::unbounded_channel::<LogEvent>();
        let rt = self.rt.clone();
        rt.spawn(async move {
            if let Err(err) = run_mcp_probe(hero, tx.clone()).await {
                let _ = tx.send(LogEvent::stderr(format!("Runner error: {err}")));
            }
        });

        cx.spawn(async move |this, cx| {
            while let Some(ev) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    app.logs.push(ev);
                    cx.notify();
                });
            }
            let _ = this.update(cx, |app, cx| {
                app.is_running = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let copy_label = if self.copied_notice {
            "Copied!"
        } else {
            "Copy MCP Config"
        };

        div()
            .w_full()
            .p_4()
            .rounded_lg()
            .bg(rgb(BG_SURFACE))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("MLBB Skin Script Harness"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!("mcp_tools: {}", self.mcp_tools_path)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("btn-refresh-env")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(BG_BUTTON))
                                    .hover(|s| s.bg(rgb(BG_BUTTON_HOVER)))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .text_sm()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_env(cx)))
                                    .child("Refresh"),
                            )
                            .child(
                                div()
                                    .id("btn-copy-mcp")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(BG_ACCENT))
                                    .hover(|s| s.bg(rgb(BG_ACCENT_HOVER)))
                                    .text_sm()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_mcp_config(cx)))
                                    .child(copy_label),
                            ),
                    ),
            )
            .child({
                let core_tools: Vec<&ToolStatus> = self
                    .tools
                    .iter()
                    .filter(|t| t.category == ToolCategory::Core)
                    .collect();
                let optional_tools: Vec<&ToolStatus> = self
                    .tools
                    .iter()
                    .filter(|t| t.category == ToolCategory::Optional)
                    .collect();
                let opt_ok = optional_tools.iter().filter(|t| t.available).count();
                let toggle_prefix = if self.show_advanced_tools {
                    "▾"
                } else {
                    "▸"
                };

                let render_badge = |tool: &ToolStatus| {
                    let dot_color = if tool.available {
                        STATUS_OK
                    } else if tool.category == ToolCategory::Core {
                        STATUS_MISSING
                    } else {
                        STATUS_OPTIONAL_MISSING
                    };
                    div()
                        .px_2p5()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgb(BG_INPUT))
                        .border_1()
                        .border_color(rgb(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size(px(8.0)).rounded_full().bg(rgb(dot_color)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(tool.name),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(TEXT_MUTED))
                                        .child(tool.detail.clone()),
                                ),
                        )
                };

                let mut section = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .children(core_tools.into_iter().map(render_badge))
                            .child(
                                div()
                                    .id("btn-toggle-advanced-tools")
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(BG_BUTTON))
                                    .hover(|s| s.bg(rgb(BG_BUTTON_HOVER)))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_advanced_tools(cx);
                                    }))
                                    .child(format!(
                                        "{toggle_prefix} Advanced / Custom 3D Tools (Opsional) ({opt_ok}/{})",
                                        optional_tools.len()
                                    )),
                            ),
                    );

                if self.show_advanced_tools {
                    section = section.child(
                        div()
                            .p_2()
                            .rounded_md()
                            .bg(rgb(BG_INPUT))
                            .border_1()
                            .border_color(rgb(BORDER_SUBTLE))
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(optional_tools.into_iter().map(render_badge)),
                    );
                }

                section
            })
    }

    fn render_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hero_border = if self.active_input == ActiveInput::HeroName {
            BORDER_FOCUS
        } else {
            BORDER_SUBTLE
        };
        let slot_border = if self.active_input == ActiveInput::SkinSlot {
            BORDER_FOCUS
        } else {
            BORDER_SUBTLE
        };
        let hero_display: SharedString = if self.hero_name.is_empty() {
            "e.g. Miya, Layla".into()
        } else {
            self.hero_name.clone().into()
        };
        let slot_display: SharedString = if self.skin_slot.is_empty() {
            "e.g. 1011".into()
        } else {
            self.skin_slot.clone().into()
        };
        let run_label = if self.is_running {
            "Running..."
        } else {
            "Run Dry-Run"
        };

        div()
            .w_full()
            .p_4()
            .rounded_lg()
            .bg(rgb(BG_SURFACE))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child("Hero Workspace & Checklist Modular"),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Hero Name"),
                            )
                            .child(
                                div()
                                    .id("input-hero-name")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(BG_INPUT))
                                    .border_1()
                                    .border_color(rgb(hero_border))
                                    .text_sm()
                                    .text_color(rgb(if self.hero_name.is_empty() {
                                        TEXT_MUTED
                                    } else {
                                        TEXT_PRIMARY
                                    }))
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::HeroName;
                                        this.focus_handle.focus(window);
                                        cx.notify();
                                    }))
                                    .child(hero_display),
                            ),
                    )
                    .child(
                        div()
                            .w(px(220.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Skin Slot / ID"),
                            )
                            .child(
                                div()
                                    .id("input-skin-slot")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(BG_INPUT))
                                    .border_1()
                                    .border_color(rgb(slot_border))
                                    .text_sm()
                                    .text_color(rgb(if self.skin_slot.is_empty() {
                                        TEXT_MUTED
                                    } else {
                                        TEXT_PRIMARY
                                    }))
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::SkinSlot;
                                        this.focus_handle.focus(window);
                                        cx.notify();
                                    }))
                                    .child(slot_display),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(self.modules.iter().enumerate().map(|(idx, module)| {
                        let box_bg = if module.checked {
                            BG_ACCENT
                        } else {
                            BG_INPUT
                        };
                        let box_border = if module.checked {
                            BG_ACCENT
                        } else {
                            BORDER_SUBTLE
                        };
                        div()
                            .id(SharedString::from(format!("chk-{}", module.id)))
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(BG_INPUT))
                            .hover(|s| s.bg(rgb(BG_BUTTON)))
                            .border_1()
                            .border_color(rgb(if module.checked {
                                BORDER_FOCUS
                            } else {
                                BORDER_SUBTLE
                            }))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_module(idx, cx);
                            }))
                            .child(
                                div()
                                    .size(px(16.0))
                                    .rounded_sm()
                                    .bg(rgb(box_bg))
                                    .border_1()
                                    .border_color(rgb(box_border))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(if module.checked { "✓" } else { "" }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(module.label),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child("Click an input field to edit, then toggle desired modules."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("btn-clear-logs")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(BG_BUTTON))
                                    .hover(|s| s.bg(rgb(BG_BUTTON_HOVER)))
                                    .border_1()
                                    .border_color(rgb(BORDER_SUBTLE))
                                    .text_sm()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_logs(cx)))
                                    .child("Clear Logs"),
                            )
                            .child(
                                div()
                                    .id("btn-run-dry-run")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(BG_ACCENT))
                                    .hover(|s| s.bg(rgb(BG_ACCENT_HOVER)))
                                    .text_sm()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.run_dry_run(cx)))
                                    .child(run_label),
                            ),
                    ),
            )
    }

    fn render_log_viewer(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_h(px(200.0))
            .w_full()
            .p_4()
            .rounded_lg()
            .bg(rgb(BG_SURFACE))
            .border_1()
            .border_color(rgb(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("Real-time Log Viewer"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(format!("{} lines", self.logs.len())),
                    ),
            )
            .child(
                div()
                    .id("log-viewer-scroll")
                    .flex_1()
                    .w_full()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(BG_INPUT))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.logs.iter().map(|entry| {
                        let (tag, color) = match entry.stream {
                            LogStream::System => ("[SYS]", LOG_SYS),
                            LogStream::Info => ("[INFO]", LOG_INFO),
                            LogStream::Stdout => ("[OUT]", LOG_OUT),
                            LogStream::Stderr => ("[ERR]", LOG_ERR),
                        };
                        div()
                            .flex()
                            .gap_2()
                            .text_xs()
                            .child(div().text_color(rgb(color)).child(tag))
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(rgb(color))
                                    .child(entry.line.clone()),
                            )
                    })),
            )
    }
}

impl Render for HarnessApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.handle_key_down(event, cx);
            }))
            .size_full()
            .p_4()
            .bg(rgb(BG_APP))
            .flex()
            .flex_col()
            .gap_3()
            .child(self.render_header(cx))
            .child(self.render_workspace(cx))
            .child(self.render_log_viewer())
    }
}
