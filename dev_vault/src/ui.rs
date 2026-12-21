use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Utc;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Key, Modifiers, RichText,
    Stroke, Vec2,
};

use crate::db::{
    CommandItem, PromptItem, VaultDb, extract_variables, resolve_variables,
};
use crate::win_clip;

// === Refactoring UI Light-Mode Tokens (Crisp Daylight Slate + Single Indigo Brand) ===
const BG_CANVAS: Color32 = Color32::from_rgb(248, 250, 252);     // #F8FAFC (Slate 50)
const BG_SURFACE: Color32 = Color32::from_rgb(255, 255, 255);    // #FFFFFF (Pure White)
const BG_WELL: Color32 = Color32::from_rgb(241, 245, 249);       // #F1F5F9 (Slate 100)
const BG_SELECTED: Color32 = Color32::from_rgb(238, 242, 255);   // #EEF2FF (Indigo 50)
const BORDER_SUBTLE: Color32 = Color32::from_rgb(226, 232, 240); // #E2E8F0 (Slate 200)
const BORDER_STRONG: Color32 = Color32::from_rgb(203, 213, 225); // #CBD5E1 (Slate 300)

const TEXT_PRIMARY: Color32 = Color32::from_rgb(15, 23, 42);     // #0F172A (17.4:1 AAA)
const TEXT_SECONDARY: Color32 = Color32::from_rgb(71, 85, 105);  // #475569 (7.1:1 AAA)
const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);    // #64748B (4.8:1 AA)

const BRAND: Color32 = Color32::from_rgb(79, 70, 229);           // #4F46E5 (Indigo 600)
const BRAND_TINT_BG: Color32 = Color32::from_rgb(238, 242, 255); // #EEF2FF
const BRAND_TINT_FG: Color32 = Color32::from_rgb(55, 48, 163);   // #3730A3 (10.5:1 AAA)

const SUCCESS_BG: Color32 = Color32::from_rgb(236, 253, 245);    // #ECFDF5
const SUCCESS_FG: Color32 = Color32::from_rgb(6, 95, 70);        // #065F46 (9.8:1 AAA)

const AMBER_BG: Color32 = Color32::from_rgb(254, 243, 199);      // #FEF3C7
const AMBER_FG: Color32 = Color32::from_rgb(180, 83, 9);         // #B45309

const DANGER: Color32 = Color32::from_rgb(225, 29, 72);          // #E11D48
const DANGER_BG: Color32 = Color32::from_rgb(255, 241, 242);     // #FFF1F2
const DANGER_FG: Color32 = Color32::from_rgb(190, 18, 60);       // #BE123C

const DEFAULT_CATEGORIES: &[&str] = &[
    "Tất cả",
    "Yêu thích",
    "Git",
    "Docker",
    "Terminal",
    "Node/NPM",
    "Database",
    "DevOps",
    "Custom",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSection {
    Prompts,
    Commands,
}

#[derive(Debug, Clone)]
enum ModalState {
    None,
    EditPrompt {
        id: Option<String>,
        key_name: String,
        detail_content: String,
        is_favorite: bool,
    },
    EditCommand {
        id: Option<String>,
        title: String,
        command: String,
        category: String,
        description: String,
        tags_text: String,
        is_favorite: bool,
    },
    FillVariables {
        cmd: CommandItem,
        vars: Vec<String>,
        values: HashMap<String, String>,
    },
    ConfirmDelete {
        is_prompt: bool,
        id: String,
        title: String,
    },
}

pub struct DevVaultApp {
    db: VaultDb,
    section: ActiveSection,
    commands: Vec<CommandItem>,
    prompts: Vec<PromptItem>,
    search: String,
    focus_search_next: bool,
    selected_category: String,
    selected_prompt_id: Option<String>,
    modal: ModalState,
    copied_flash: Option<(String, Instant)>,
    toast: Option<(String, bool, Instant)>,
}

impl DevVaultApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_light_theme_and_fonts(&cc.egui_ctx);

        let db = VaultDb::open().expect("Không thể mở SQLite DB tại E:\\mini-app\\dev_vault.db");
        let commands = db.list_commands();
        let prompts = db.list_prompts();
        let selected_prompt_id = prompts.first().map(|p| p.id.clone());

        Self {
            db,
            section: ActiveSection::Prompts,
            commands,
            prompts,
            search: String::new(),
            focus_search_next: false,
            selected_category: "Tất cả".into(),
            selected_prompt_id,
            modal: ModalState::None,
            copied_flash: None,
            toast: None,
        }
    }

    fn reload_all(&mut self) {
        self.commands = self.db.list_commands();
        self.prompts = self.db.list_prompts();
        if let Some(ref sel) = self.selected_prompt_id {
            if !self.prompts.iter().any(|p| &p.id == sel) {
                self.selected_prompt_id = self.prompts.first().map(|p| p.id.clone());
            }
        } else {
            self.selected_prompt_id = self.prompts.first().map(|p| p.id.clone());
        }
    }

    fn copy_with_feedback(&mut self, id: &str, text: &str, label: &str) {
        if win_clip::copy_text_to_clipboard(text) {
            self.copied_flash = Some((id.to_string(), Instant::now()));
            self.toast = Some((format!("Đã sao chép: {label}"), false, Instant::now()));
        } else {
            self.toast = Some(("Không thể truy cập Clipboard Windows.".into(), true, Instant::now()));
        }
    }

    fn is_recently_copied(&self, id: &str) -> bool {
        self.copied_flash
            .as_ref()
            .map(|(cid, ts)| cid == id && ts.elapsed() < Duration::from_millis(1600))
            .unwrap_or(false)
    }

    fn open_new_modal(&mut self) {
        match self.section {
            ActiveSection::Prompts => {
                self.modal = ModalState::EditPrompt {
                    id: None,
                    key_name: String::new(),
                    detail_content: String::new(),
                    is_favorite: false,
                };
            }
            ActiveSection::Commands => {
                let default_cat = if self.selected_category == "Tất cả"
                    || self.selected_category == "Yêu thích"
                {
                    "Custom".into()
                } else {
                    self.selected_category.clone()
                };
                self.modal = ModalState::EditCommand {
                    id: None,
                    title: String::new(),
                    command: String::new(),
                    category: default_cat,
                    description: String::new(),
                    tags_text: String::new(),
                    is_favorite: false,
                };
            }
        }
    }
}

impl eframe::App for DevVaultApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keyboard shortcuts: Ctrl+K (search), Ctrl+1 (Prompts), Ctrl+2 (Commands), Ctrl+N (New), Esc (close modal)
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K)) {
            self.focus_search_next = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Num1)) {
            self.section = ActiveSection::Prompts;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Num2)) {
            self.section = ActiveSection::Commands;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::N))
            && matches!(self.modal, ModalState::None)
        {
            self.open_new_modal();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            && !matches!(self.modal, ModalState::None)
        {
            self.modal = ModalState::None;
        }

        // Keep flash/toast animations crisp without spinning CPU
        if self.copied_flash.is_some() || self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        // ================= TOP NAVIGATION SHELL (BRIGHT PURE WHITE) =================
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Brand
                    ui.label(
                        RichText::new("DevVault")
                            .size(18.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(14.0);

                    // Segmented Section Switcher (Prompts / Commands)
                    egui::Frame::new()
                        .fill(BG_WELL)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                section_pill(
                                    ui,
                                    &mut self.section,
                                    ActiveSection::Prompts,
                                    &format!("Prompts ({})", self.prompts.len()),
                                );
                                section_pill(
                                    ui,
                                    &mut self.section,
                                    ActiveSection::Commands,
                                    &format!("Commands ({})", self.commands.len()),
                                );
                            });
                        });

                    ui.add_space(14.0);

                    // Clean Light Search Pill
                    egui::Frame::new()
                        .fill(BG_WELL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let search_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.search)
                                        .frame(false)
                                        .hint_text("Tìm nhanh... (Ctrl+K)")
                                        .desired_width(270.0)
                                        .margin(egui::Margin::symmetric(4, 5)),
                                );
                                if self.focus_search_next {
                                    search_resp.request_focus();
                                    self.focus_search_next = false;
                                }
                                if !self.search.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("✕").size(12.0).color(TEXT_MUTED),
                                            )
                                            .fill(Color32::TRANSPARENT),
                                        )
                                        .on_hover_text("Xóa tìm kiếm")
                                        .clicked()
                                {
                                    self.search.clear();
                                }
                            });
                        });

                    // Right Actions: Secondary Backup + Single Solid Primary CTA (RUI-031)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cta_label = match self.section {
                            ActiveSection::Prompts => "+ Thêm Prompt",
                            ActiveSection::Commands => "+ Thêm Lệnh",
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(cta_label)
                                        .size(13.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(BRAND)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(118.0, 32.0)),
                            )
                            .clicked()
                        {
                            self.open_new_modal();
                        }

                        ui.add_space(6.0);

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Backup JSON").size(12.0).color(TEXT_SECONDARY),
                                )
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(92.0, 32.0)),
                            )
                            .on_hover_text("Xuất bản sao lưu JSON toàn bộ Prompt & Command")
                            .clicked()
                        {
                            match self.db.export_json_backup() {
                                Ok(p) => {
                                    self.toast = Some((
                                        format!("Đã xuất backup: {}", p.display()),
                                        false,
                                        Instant::now(),
                                    ));
                                }
                                Err(e) => {
                                    self.toast = Some((e, true, Instant::now()));
                                }
                            }
                        }
                    });
                });
            });

        // ================= BOTTOM STATUS BAR =================
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(20, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, is_err, ts)) = &self.toast
                        && ts.elapsed() < Duration::from_secs(6)
                    {
                        let (bg, fg) = if *is_err {
                            (DANGER_BG, DANGER_FG)
                        } else {
                            (SUCCESS_BG, SUCCESS_FG)
                        };
                        egui::Frame::new()
                            .fill(bg)
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(12.0).strong().color(fg));
                            });
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "SQLite: {}  ·  Ctrl+K tìm  ·  Ctrl+1/2 chuyển tab  ·  Ctrl+N thêm mới",
                                self.db.path.display()
                            ))
                            .size(11.5)
                            .color(TEXT_MUTED),
                        );
                    }
                });
            });

        // ================= MAIN CONTENT =================
        match self.section {
            ActiveSection::Prompts => self.render_prompts_workspace(ctx),
            ActiveSection::Commands => {
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(BG_CANVAS)
                            .inner_margin(egui::Margin::symmetric(20, 16)),
                    )
                    .show(ctx, |ui| self.render_commands_workspace(ui));
            }
        }

        // ================= MODALS =================
        self.render_modal(ctx);
    }
}

impl DevVaultApp {
    fn render_prompts_workspace(&mut self, ctx: &egui::Context) {
        let q = self.search.trim().to_lowercase();
        let filtered: Vec<PromptItem> = self
            .prompts
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.key_name.to_lowercase().contains(&q)
                    || p.detail_content.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(BG_CANVAS)
                        .inner_margin(egui::Margin::symmetric(20, 16)),
                )
                .show(ctx, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Không tìm thấy Prompt nào phù hợp")
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Thử từ khóa khác hoặc bấm '+ Thêm Prompt' ở góc trên.")
                                    .size(13.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                });
            return;
        }

        let selected_prompt = self
            .selected_prompt_id
            .as_ref()
            .and_then(|id| filtered.iter().find(|p| &p.id == id))
            .or_else(|| filtered.first())
            .cloned();

        let mut action_copy: Option<(String, String, String)> = None;
        let mut action_fav: Option<String> = None;
        let mut action_edit: Option<PromptItem> = None;
        let mut action_delete: Option<(String, String)> = None;

        // === LEFT VERTICAL SIDEBAR (Native SidePanel -> guaranteed vertical stack + resizable!) ===
        egui::SidePanel::left("prompts_left_sidebar")
            .resizable(true)
            .default_width(370.0)
            .width_range(280.0..=520.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(10, 10)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("prompts_list_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for p in &filtered {
                            let is_sel = selected_prompt
                                .as_ref()
                                .map(|s| s.id == p.id)
                                .unwrap_or(false);
                            let copied = self.is_recently_copied(&p.id);

                            let row_bg = if is_sel { BG_SELECTED } else { BG_SURFACE };
                            let row_border = if is_sel {
                                Color32::from_rgb(199, 210, 254)
                            } else {
                                BORDER_SUBTLE
                            };

                            egui::Frame::new()
                                .fill(row_bg)
                                .stroke(Stroke::new(1.0_f32, row_border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            let star_col =
                                                if p.is_favorite { AMBER_FG } else { TEXT_MUTED };
                                            let star_txt = if p.is_favorite { "★" } else { "☆" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(star_txt)
                                                            .size(13.5)
                                                            .color(star_col),
                                                    )
                                                    .fill(Color32::TRANSPARENT),
                                                )
                                                .clicked()
                                            {
                                                action_fav = Some(p.id.clone());
                                            }

                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if copy_chip_btn(ui, copied) {
                                                        action_copy = Some((
                                                            p.id.clone(),
                                                            p.detail_content.clone(),
                                                            p.key_name.clone(),
                                                        ));
                                                    }
                                                    ui.add_space(6.0);
                                                    let title_col = if is_sel {
                                                        BRAND_TINT_FG
                                                    } else {
                                                        TEXT_PRIMARY
                                                    };
                                                    ui.with_layout(
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let resp = ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&p.key_name)
                                                                        .size(13.5)
                                                                        .strong()
                                                                        .color(title_col),
                                                                )
                                                                .truncate()
                                                                .sense(egui::Sense::click()),
                                                            );
                                                            if resp.clicked() {
                                                                self.selected_prompt_id =
                                                                    Some(p.id.clone());
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                        });

                                        let snippet: String = p
                                            .detail_content
                                            .replace('\n', " ")
                                            .chars()
                                            .take(64)
                                            .collect();
                                        let sub_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(snippet)
                                                    .size(11.5)
                                                    .color(TEXT_MUTED),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        if sub_resp.clicked() {
                                            self.selected_prompt_id = Some(p.id.clone());
                                        }
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });
            });

        // === RIGHT READING & ACTION PANE ===
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_height(ui.available_height());

                        if let Some(p) = selected_prompt {
                            let copied = self.is_recently_copied(&p.id);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&p.key_name)
                                            .size(18.0)
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    );
                                    let char_cnt = p.detail_content.chars().count();
                                    let word_cnt = p.detail_content.split_whitespace().count();
                                    ui.label(
                                        RichText::new(format!("{word_cnt} từ  ·  {char_cnt} ký tự"))
                                            .size(12.0)
                                            .color(TEXT_MUTED),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Xóa")
                                                        .size(12.5)
                                                        .color(DANGER_FG),
                                                )
                                                .fill(DANGER_BG)
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(56.0, 32.0)),
                                            )
                                            .clicked()
                                        {
                                            action_delete =
                                                Some((p.id.clone(), p.key_name.clone()));
                                        }

                                        ui.add_space(6.0);

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Sửa")
                                                        .size(12.5)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .fill(BG_WELL)
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(58.0, 32.0)),
                                            )
                                            .clicked()
                                        {
                                            action_edit = Some(p.clone());
                                        }

                                        ui.add_space(6.0);

                                        let (bg, fg, lbl) = if copied {
                                            (SUCCESS_BG, SUCCESS_FG, "✓ Đã sao chép!")
                                        } else {
                                            (BRAND, Color32::WHITE, "Copy Prompt")
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl)
                                                        .size(13.0)
                                                        .strong()
                                                        .color(fg),
                                                )
                                                .fill(bg)
                                                .corner_radius(CornerRadius::same(7))
                                                .min_size(Vec2::new(124.0, 32.0)),
                                            )
                                            .clicked()
                                        {
                                            action_copy = Some((
                                                p.id.clone(),
                                                p.detail_content.clone(),
                                                p.key_name.clone(),
                                            ));
                                        }
                                    },
                                );
                            });

                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(10.0);

                            egui::Frame::new()
                                .fill(BG_WELL)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_height(ui.available_height());
                                    egui::ScrollArea::vertical()
                                        .id_salt("prompt_detail_scroll")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&p.detail_content)
                                                        .size(13.5)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });
                                });
                        }
                    });
            });

        if let Some((id, txt, lbl)) = action_copy {
            self.copy_with_feedback(&id, &txt, &lbl);
        }
        if let Some(id) = action_fav {
            let _ = self.db.toggle_prompt_fav(&id);
            self.reload_all();
        }
        if let Some(p) = action_edit {
            self.modal = ModalState::EditPrompt {
                id: Some(p.id),
                key_name: p.key_name,
                detail_content: p.detail_content,
                is_favorite: p.is_favorite,
            };
        }
        if let Some((id, title)) = action_delete {
            self.modal = ModalState::ConfirmDelete {
                is_prompt: true,
                id,
                title,
            };
        }
    }

    fn render_commands_workspace(&mut self, ui: &mut egui::Ui) {
        // Category Filter Pill Rail
        let mut categories: Vec<String> = DEFAULT_CATEGORIES.iter().map(|s| s.to_string()).collect();
        for c in &self.commands {
            if !c.category.is_empty() && !categories.iter().any(|x| x.eq_ignore_ascii_case(&c.category)) {
                categories.push(c.category.clone());
            }
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for cat in &categories {
                let active = self.selected_category == *cat;
                let (bg, fg, border) = if active {
                    (BRAND_TINT_BG, BRAND_TINT_FG, Color32::from_rgb(165, 180, 252))
                } else {
                    (BG_SURFACE, TEXT_SECONDARY, BORDER_SUBTLE)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(cat).size(12.0).strong().color(fg))
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, border))
                            .corner_radius(CornerRadius::same(14))
                            .min_size(Vec2::new(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.selected_category = cat.clone();
                }
            }
        });

        ui.add_space(12.0);

        let q = self.search.trim().to_lowercase();
        let filtered: Vec<CommandItem> = self
            .commands
            .iter()
            .filter(|c| {
                let cat_ok = match self.selected_category.as_str() {
                    "Tất cả" => true,
                    "Yêu thích" => c.is_favorite,
                    other => c.category.eq_ignore_ascii_case(other),
                };
                if !cat_ok {
                    return false;
                }
                q.is_empty()
                    || c.title.to_lowercase().contains(&q)
                    || c.command.to_lowercase().contains(&q)
                    || c.description.to_lowercase().contains(&q)
                    || c.category.to_lowercase().contains(&q)
                    || c.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Không có câu lệnh nào trong mục này")
                            .size(15.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Đổi bộ lọc danh mục hoặc bấm '+ Thêm Lệnh' ở góc trên.")
                            .size(13.0)
                            .color(TEXT_MUTED),
                    );
                });
            });
            return;
        }

        let mut action_copy: Option<(String, String, String)> = None;
        let mut action_vars: Option<CommandItem> = None;
        let mut action_fav: Option<String> = None;
        let mut action_edit: Option<CommandItem> = None;
        let mut action_delete: Option<(String, String)> = None;

        egui::ScrollArea::vertical()
            .id_salt("commands_grid_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for pair in filtered.chunks(2) {
                    ui.columns(2, |cols| {
                        for (idx, cmd) in pair.iter().enumerate() {
                            let col_ui = &mut cols[idx];
                            let copied = self.is_recently_copied(&cmd.id);
                            let vars = extract_variables(&cmd.command);

                            egui::Frame::new()
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(14))
                                .show(col_ui, |ui| {
                                    ui.set_width(ui.available_width());

                                    // Header row: Title + Category Pill + Star
                                    ui.horizontal(|ui| {
                                        let star_col = if cmd.is_favorite { AMBER_FG } else { TEXT_MUTED };
                                        let star_txt = if cmd.is_favorite { "★" } else { "☆" };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(star_txt).size(14.0).color(star_col),
                                                )
                                                .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            action_fav = Some(cmd.id.clone());
                                        }

                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&cmd.title)
                                                    .size(14.0)
                                                    .strong()
                                                    .color(TEXT_PRIMARY),
                                            )
                                            .truncate(),
                                        );

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                egui::Frame::new()
                                                    .fill(BRAND_TINT_BG)
                                                    .corner_radius(CornerRadius::same(10))
                                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(&cmd.category)
                                                                .size(11.0)
                                                                .strong()
                                                                .color(BRAND_TINT_FG),
                                                        );
                                                    });
                                            },
                                        );
                                    });

                                    if !cmd.description.is_empty() {
                                        ui.add_space(3.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&cmd.description)
                                                    .size(12.0)
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .wrap(),
                                        );
                                    }

                                    ui.add_space(8.0);

                                    // Crisp Light Code Well
                                    egui::Frame::new()
                                        .fill(BG_WELL)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .corner_radius(CornerRadius::same(7))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&cmd.command)
                                                        .monospace()
                                                        .size(12.0)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });

                                    ui.add_space(9.0);

                                    // Footer row: Tags + Actions
                                    ui.horizontal(|ui| {
                                        for tag in cmd.tags.iter().take(3) {
                                            ui.label(
                                                RichText::new(format!("#{tag}"))
                                                    .size(11.0)
                                                    .color(TEXT_MUTED),
                                            );
                                        }

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Xóa").size(11.5).color(DANGER_FG),
                                                        )
                                                        .fill(DANGER_BG)
                                                        .corner_radius(CornerRadius::same(5)),
                                                    )
                                                    .clicked()
                                                {
                                                    action_delete = Some((cmd.id.clone(), cmd.title.clone()));
                                                }

                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Sửa").size(11.5).color(TEXT_SECONDARY),
                                                        )
                                                        .fill(BG_WELL)
                                                        .corner_radius(CornerRadius::same(5)),
                                                    )
                                                    .clicked()
                                                {
                                                    action_edit = Some(cmd.clone());
                                                }

                                                if !vars.is_empty()
                                                    && ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("Điền biến")
                                                                    .size(11.5)
                                                                    .strong()
                                                                    .color(AMBER_FG),
                                                            )
                                                            .fill(AMBER_BG)
                                                            .corner_radius(CornerRadius::same(5)),
                                                        )
                                                        .on_hover_text(format!(
                                                            "Lệnh có tham số: {}",
                                                            vars.join(", ")
                                                        ))
                                                        .clicked()
                                                {
                                                    action_vars = Some(cmd.clone());
                                                }

                                                if copy_chip_btn(ui, copied) {
                                                    action_copy = Some((
                                                        cmd.id.clone(),
                                                        cmd.command.clone(),
                                                        cmd.title.clone(),
                                                    ));
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    });
                    ui.add_space(10.0);
                }
            });

        if let Some((id, txt, lbl)) = action_copy {
            self.copy_with_feedback(&id, &txt, &lbl);
        }
        if let Some(cmd) = action_vars {
            let vars = extract_variables(&cmd.command);
            let mut values = HashMap::new();
            for v in &vars {
                values.insert(v.clone(), String::new());
            }
            self.modal = ModalState::FillVariables { cmd, vars, values };
        }
        if let Some(id) = action_fav {
            let _ = self.db.toggle_command_fav(&id);
            self.reload_all();
        }
        if let Some(c) = action_edit {
            self.modal = ModalState::EditCommand {
                id: Some(c.id),
                title: c.title,
                command: c.command,
                category: c.category,
                description: c.description,
                tags_text: c.tags.join(", "),
                is_favorite: c.is_favorite,
            };
        }
        if let Some((id, title)) = action_delete {
            self.modal = ModalState::ConfirmDelete {
                is_prompt: false,
                id,
                title,
            };
        }
    }

    fn render_modal(&mut self, ctx: &egui::Context) {
        let mut close_modal = false;
        let mut save_prompt_action: Option<PromptItem> = None;
        let mut save_cmd_action: Option<CommandItem> = None;
        let mut copy_resolved_action: Option<(String, String, String)> = None;
        let mut do_delete_action: Option<(bool, String, String)> = None;

        match &mut self.modal {
            ModalState::None => {}
            ModalState::EditPrompt {
                id,
                key_name,
                detail_content,
                is_favorite,
            } => {
                let win_title = if id.is_some() {
                    "Sửa Prompt"
                } else {
                    "Thêm Prompt mới"
                };
                egui::Window::new(win_title)
                    .collapsible(false)
                    .resizable(true)
                    .default_width(640.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(RichText::new("Tên Prompt").size(12.5).strong().color(TEXT_SECONDARY));
                        ui.add(
                            egui::TextEdit::singleline(key_name)
                                .hint_text("vd: Code Reviewer chuẩn Senior...")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(10.0);

                        ui.label(RichText::new("Nội dung chi tiết").size(12.5).strong().color(TEXT_SECONDARY));
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(detail_content)
                                        .desired_rows(12)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("Nhập nội dung prompt..."),
                                );
                            });
                        ui.add_space(8.0);
                        ui.checkbox(is_favorite, "Ghim yêu thích (★)");
                        ui.add_space(12.0);

                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_save = !key_name.trim().is_empty();
                                if ui
                                    .add_enabled(
                                        can_save,
                                        egui::Button::new(
                                            RichText::new("Lưu Prompt")
                                                .size(13.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BRAND)
                                        .corner_radius(CornerRadius::same(7))
                                        .min_size(Vec2::new(110.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    let now = Utc::now().to_rfc3339();
                                    let pid = id.clone().unwrap_or_else(|| {
                                        format!("prompt-{}", Utc::now().timestamp_millis())
                                    });
                                    save_prompt_action = Some(PromptItem {
                                        id: pid,
                                        key_name: key_name.clone(),
                                        detail_content: detail_content.clone(),
                                        is_favorite: *is_favorite,
                                        created_at: String::new(),
                                        updated_at: now,
                                    });
                                    close_modal = true;
                                }
                                ui.add_space(8.0);
                                if ui.button("Hủy").clicked() {
                                    close_modal = true;
                                }
                            });
                        });
                    });
            }

            ModalState::EditCommand {
                id,
                title,
                command,
                category,
                description,
                tags_text,
                is_favorite,
            } => {
                let win_title = if id.is_some() {
                    "Sửa Câu Lệnh"
                } else {
                    "Thêm Câu Lệnh mới"
                };
                egui::Window::new(win_title)
                    .collapsible(false)
                    .resizable(true)
                    .default_width(580.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(RichText::new("Tiêu đề lệnh").size(12.5).strong().color(TEXT_SECONDARY));
                        ui.add(
                            egui::TextEdit::singleline(title)
                                .hint_text("vd: Build Rust Release")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(8.0);

                        ui.label(
                            RichText::new("Câu lệnh (dùng <tham_so> hoặc [tham_so] để tự hỏi điền biến)")
                                .size(12.5)
                                .strong()
                                .color(TEXT_SECONDARY),
                        );
                        ui.add(
                            egui::TextEdit::multiline(command)
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .hint_text("vd: git checkout -b <branch_name>"),
                        );
                        ui.add_space(8.0);

                        ui.columns(2, |cols| {
                            cols[0].label(RichText::new("Danh mục").size(12.0).strong().color(TEXT_SECONDARY));
                            egui::ComboBox::from_id_salt("cmd_cat_combo")
                                .selected_text(category.as_str())
                                .show_ui(&mut cols[0], |ui| {
                                    for c in ["Git", "Docker", "Terminal", "Node/NPM", "Database", "DevOps", "Custom"] {
                                        ui.selectable_value(category, c.to_string(), c);
                                    }
                                });

                            cols[1].label(RichText::new("Tags (phân cách dấu phẩy)").size(12.0).strong().color(TEXT_SECONDARY));
                            cols[1].add(
                                egui::TextEdit::singleline(tags_text)
                                    .hint_text("rust, build, deploy")
                                    .desired_width(f32::INFINITY),
                            );
                        });

                        ui.add_space(8.0);
                        ui.label(RichText::new("Mô tả ngắn").size(12.0).strong().color(TEXT_SECONDARY));
                        ui.add(
                            egui::TextEdit::singleline(description)
                                .hint_text("Ghi chú công dụng...")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(6.0);
                        ui.checkbox(is_favorite, "Ghim yêu thích (★)");
                        ui.add_space(12.0);

                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_save = !title.trim().is_empty() && !command.trim().is_empty();
                                if ui
                                    .add_enabled(
                                        can_save,
                                        egui::Button::new(
                                            RichText::new("Lưu Lệnh")
                                                .size(13.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BRAND)
                                        .corner_radius(CornerRadius::same(7))
                                        .min_size(Vec2::new(105.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    let now = Utc::now().to_rfc3339();
                                    let cid = id.clone().unwrap_or_else(|| {
                                        format!("cmd-{}", Utc::now().timestamp_millis())
                                    });
                                    let tags: Vec<String> = tags_text
                                        .split(',')
                                        .map(|s| s.trim().to_lowercase())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    save_cmd_action = Some(CommandItem {
                                        id: cid,
                                        title: title.clone(),
                                        command: command.clone(),
                                        category: category.clone(),
                                        description: description.clone(),
                                        tags,
                                        is_favorite: *is_favorite,
                                        created_at: String::new(),
                                        updated_at: now,
                                    });
                                    close_modal = true;
                                }
                                ui.add_space(8.0);
                                if ui.button("Hủy").clicked() {
                                    close_modal = true;
                                }
                            });
                        });
                    });
            }

            ModalState::FillVariables { cmd, vars, values } => {
                egui::Window::new("Điền Tham Số Câu Lệnh")
                    .collapsible(false)
                    .resizable(false)
                    .default_width(520.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(RichText::new(&cmd.title).size(14.5).strong().color(TEXT_PRIMARY));
                        if !cmd.description.is_empty() {
                            ui.label(RichText::new(&cmd.description).size(12.0).color(TEXT_MUTED));
                        }
                        ui.add_space(10.0);

                        for v in vars.iter() {
                            ui.label(
                                RichText::new(format!("<{v}>"))
                                    .monospace()
                                    .size(12.0)
                                    .strong()
                                    .color(BRAND_TINT_FG),
                            );
                            let entry = values.entry(v.clone()).or_default();
                            ui.add(
                                egui::TextEdit::singleline(entry)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text(format!("Nhập giá trị cho {v}..."))
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(6.0);
                        }

                        let resolved = resolve_variables(&cmd.command, values);
                        ui.add_space(4.0);
                        ui.label(RichText::new("Xem trước câu lệnh:").size(12.0).strong().color(TEXT_SECONDARY));
                        egui::Frame::new()
                            .fill(BG_WELL)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&resolved)
                                            .monospace()
                                            .size(12.5)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .wrap(),
                                );
                            });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Copy Câu Lệnh")
                                                .size(13.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BRAND)
                                        .corner_radius(CornerRadius::same(7))
                                        .min_size(Vec2::new(125.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    copy_resolved_action =
                                        Some((cmd.id.clone(), resolved, cmd.title.clone()));
                                    close_modal = true;
                                }
                                ui.add_space(8.0);
                                if ui.button("Hủy").clicked() {
                                    close_modal = true;
                                }
                            });
                        });
                    });
            }

            ModalState::ConfirmDelete { is_prompt, id, title } => {
                egui::Window::new("Xác nhận xóa")
                    .collapsible(false)
                    .resizable(false)
                    .default_width(400.0)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        let kind = if *is_prompt { "Prompt" } else { "Câu lệnh" };
                        ui.label(
                            RichText::new(format!("Bạn chắc chắn muốn xóa {kind} này?"))
                                .size(13.5)
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new(title.as_str()).size(14.0).strong().color(DANGER_FG));
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Xóa vĩnh viễn")
                                                .size(12.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(DANGER)
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(108.0, 30.0)),
                                    )
                                    .clicked()
                                {
                                    do_delete_action = Some((*is_prompt, id.clone(), title.clone()));
                                    close_modal = true;
                                }
                                ui.add_space(8.0);
                                if ui.button("Hủy").clicked() {
                                    close_modal = true;
                                }
                            });
                        });
                    });
            }
        }

        if let Some(p) = save_prompt_action {
            let pid = p.id.clone();
            match self.db.upsert_prompt(&p) {
                Ok(()) => {
                    self.selected_prompt_id = Some(pid);
                    self.reload_all();
                    self.toast = Some((format!("Đã lưu Prompt: {}", p.key_name), false, Instant::now()));
                }
                Err(e) => self.toast = Some((e, true, Instant::now())),
            }
        }
        if let Some(c) = save_cmd_action {
            match self.db.upsert_command(&c) {
                Ok(()) => {
                    self.reload_all();
                    self.toast = Some((format!("Đã lưu Lệnh: {}", c.title), false, Instant::now()));
                }
                Err(e) => self.toast = Some((e, true, Instant::now())),
            }
        }
        if let Some((id, txt, lbl)) = copy_resolved_action {
            self.copy_with_feedback(&id, &txt, &lbl);
        }
        if let Some((is_prompt, id, title)) = do_delete_action {
            let res = if is_prompt {
                self.db.delete_prompt(&id)
            } else {
                self.db.delete_command(&id)
            };
            match res {
                Ok(()) => {
                    self.reload_all();
                    self.toast = Some((format!("Đã xóa: {title}"), false, Instant::now()));
                }
                Err(e) => self.toast = Some((e, true, Instant::now())),
            }
        }
        if close_modal {
            self.modal = ModalState::None;
        }
    }
}

fn section_pill(
    ui: &mut egui::Ui,
    current: &mut ActiveSection,
    target: ActiveSection,
    label: &str,
) {
    let selected = *current == target;
    let fill = if selected { BG_SURFACE } else { Color32::TRANSPARENT };
    let text_col = if selected { BRAND_TINT_FG } else { TEXT_SECONDARY };
    let stroke = if selected {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else {
        Stroke::NONE
    };
    if ui
        .add(
            egui::Button::new(RichText::new(label).size(12.5).strong().color(text_col))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(112.0, 26.0)),
        )
        .clicked()
    {
        *current = target;
    }
}

fn copy_chip_btn(ui: &mut egui::Ui, copied: bool) -> bool {
    let (bg, fg, lbl) = if copied {
        (SUCCESS_BG, SUCCESS_FG, "✓ Đã chép")
    } else {
        (BRAND_TINT_BG, BRAND_TINT_FG, "Copy")
    };
    ui.add(
        egui::Button::new(RichText::new(lbl).size(11.5).strong().color(fg))
            .fill(bg)
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::new(56.0, 24.0)),
    )
    .clicked()
}

fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(32),
        })
}

fn setup_light_theme_and_fonts(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_WELL;
    visuals.faint_bg_color = BG_WELL;

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BG_WELL;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(226, 232, 240);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BRAND);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.active.bg_fill = BRAND;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

    visuals.selection.bg_fill = Color32::from_rgb(199, 210, 254);
    visuals.selection.stroke = Stroke::new(1.0_f32, BRAND_TINT_FG);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_style(style);

    let mut fonts = FontDefinitions::default();
    for (name, path) in [
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("arial", r"C:\Windows\Fonts\arial.ttf"),
        ("segoe_sym", r"C:\Windows\Fonts\seguisym.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), FontData::from_owned(bytes).into());
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                if name == "segoe_ui" {
                    fam.insert(0, name.to_owned());
                } else {
                    fam.push(name.to_owned());
                }
            }
        }
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".to_owned(), FontData::from_owned(bytes).into());
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "consolas".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}
