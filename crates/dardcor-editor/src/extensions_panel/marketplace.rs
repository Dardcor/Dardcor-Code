/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use super::*;
use dardcor_router::gallery::{self, IconRequest, Listing};
use std::sync::mpsc::{channel, Receiver};

enum Response {
    Results(Result<Vec<Listing>, String>),
    Icon(String, Vec<u8>),
    Details(String, Result<String, String>),
}

#[derive(Default)]
pub(super) struct Marketplace {
    query: String,
    rows: Vec<Listing>,
    textures: std::collections::HashMap<String, egui::TextureHandle>,
    selected_id: Option<String>,
    readme_cache: std::collections::HashMap<String, Result<String, String>>,
    readme_loading: Option<String>,
    pending: Option<Receiver<Response>>,
    details_rx: Option<Receiver<Response>>,
    installation: Option<Receiver<Result<String, String>>>,
    deadline: Option<f64>,
    page: usize,
    more: bool,
    busy: bool,
    error: Option<String>,
    pub(super) notice: Option<String>,
}

impl Marketplace {
    pub(super) fn refresh(&mut self) {
        self.query.clear();
        self.selected_id = None;
    }

    fn request(&mut self, ctx: egui::Context) {
        let (tx, rx) = channel();
        self.pending = Some(rx);
        self.busy = true;
        self.error = None;
        let query = self.query.clone();
        let page = self.page;
        std::thread::spawn(move || {
            let result = gallery::search(&query, page);
            let icon_reqs: Vec<IconRequest> = result
                .as_ref()
                .ok()
                .into_iter()
                .flatten()
                .map(|r| IconRequest {
                    id: r.id.clone(),
                    version: r.version.clone(),
                    primary_url: r.icon_url.clone(),
                    fallback_url: r.icon_fallback_url.clone(),
                })
                .collect();
            if tx.send(Response::Results(result)).is_err() {
                return;
            }
            ctx.request_repaint();
            if icon_reqs.is_empty() {
                return;
            }
            let (icon_tx, icon_rx) = channel();
            let ctx_for_icons = ctx.clone();
            let worker = std::thread::spawn(move || {
                gallery::fetch_icons(icon_reqs, icon_tx, move || {
                    ctx_for_icons.request_repaint();
                });
            });
            for (id, bytes) in icon_rx {
                if tx.send(Response::Icon(id, bytes)).is_err() {
                    break;
                }
            }
            let _ = worker.join();
        });
    }

    fn request_details(&mut self, ctx: egui::Context, id: String, url: String) {
        let (tx, rx) = channel();
        self.details_rx = Some(rx);
        self.readme_loading = Some(id.clone());
        std::thread::spawn(move || {
            let res = gallery::details(&url);
            let _ = tx.send(Response::Details(id, res));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self, ui: &egui::Ui, query: &str) -> bool {
        let time = ui.input(|i| i.time);
        if query != self.query {
            self.query = query.to_owned();
            self.pending = None;
            self.rows.clear();
            self.textures.clear();
            self.selected_id = None;
            self.readme_loading = None;
            self.details_rx = None;
            self.error = None;
            self.more = false;
            self.busy = false;
            self.page = 1;
            self.deadline = (!query.is_empty()).then_some(time + 0.35);
        }
        if let Some(at) = self.deadline {
            if time >= at {
                self.deadline = None;
                self.request(ui.ctx().clone());
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
        if let Some(rx) = &self.pending {
            for event in rx.try_iter() {
                match event {
                    Response::Results(result) => {
                        self.busy = false;
                        match result {
                            Ok(items) => {
                                self.more = items.len() == 25;
                                self.rows.extend(items);
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                    Response::Icon(id, bytes) => {
                        if let Some(image) = decode_icon_color_image(&bytes) {
                            self.textures.insert(
                                id.clone(),
                                ui.ctx().load_texture(
                                    format!("ext_icon_{id}"),
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ),
                            );
                        }
                    }
                    Response::Details(_, _) => {}
                }
            }
        }
        if let Some(rx) = &self.details_rx {
            for event in rx.try_iter() {
                if let Response::Details(id, res) = event {
                    if self.readme_loading.as_deref() == Some(&id) {
                        self.readme_loading = None;
                    }
                    self.readme_cache.insert(id, res);
                }
            }
        }
        if let Some(result) = self.installation.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.installation = None;
            self.notice = Some(result.unwrap_or_else(|e| format!("Installation failed: {e}")));
            return true;
        }
        false
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        installed: &[dardcor_extensions::InstalledExtension],
        root: Option<PathBuf>,
        palette: &ThemePalette,
    ) {
        if let Some(sel_id) = self.selected_id.clone() {
            if let Some(row) = self.rows.iter().find(|r| r.id == sel_id).cloned() {
                self.render_detail_view(ui, &row, installed, root, palette);
                return;
            }
            self.selected_id = None;
        }

        if self.busy || self.deadline.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.spinner();
                ui.label(
                    RichText::new("Searching Marketplace...")
                        .size(11.5)
                        .color(palette.muted),
                );
            });
            ui.add_space(6.0);
        } else if let Some(e) = &self.error {
            let mut retry = false;
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(e.as_str()).size(11.5).color(palette.muted));
                if ui.button("Retry").clicked() {
                    retry = true;
                }
            });
            if retry {
                self.request(ui.ctx().clone());
            }
        } else if self.rows.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("No extensions found.")
                        .size(11.5)
                        .color(palette.muted),
                );
            });
        }

        let mut install: Option<(String, String)> = None;
        let mut open_detail: Option<(String, Option<String>)> = None;
        let layout_mode = extension_row_layout_mode(ui.available_width());
        let icon_dim = if layout_mode == RowLayoutMode::Compact {
            32.0
        } else {
            42.0
        };

        for row in &self.rows {
            let present = installed.iter().any(|e| e.id.eq_ignore_ascii_case(&row.id));
            let row_w = ui.available_width().max(120.0);
            let row_resp = egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width((row_w - 16.0).max(80.0));
                    ui.horizontal(|ui| {
                        let tex = self.textures.get(&row.id);
                        paint_extension_icon_box(ui, tex, icon_dim, palette);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            let text_w = (ui.available_width() - 4.0).max(40.0);
                            ui.set_max_width(text_w);
                            ui.horizontal(|ui| {
                                let stats_reserve = match layout_mode {
                                    RowLayoutMode::Compact => 0.0,
                                    RowLayoutMode::Standard => {
                                        if row.installs > 0 || row.rating > 0.0 {
                                            72.0
                                        } else {
                                            0.0
                                        }
                                    }
                                    RowLayoutMode::Wide => 104.0,
                                };
                                let title_w = (ui.available_width() - stats_reserve).max(40.0);
                                let title_resp = ui.add_sized(
                                    [title_w, 17.0],
                                    egui::Label::new(
                                        RichText::new(&row.title)
                                            .size(12.5)
                                            .color(if palette.dark {
                                                Color32::WHITE
                                            } else {
                                                palette.text
                                            })
                                            .strong(),
                                    )
                                    .truncate()
                                    .sense(Sense::click()),
                                );
                                if title_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if title_resp.clicked() {
                                    open_detail = Some((row.id.clone(), row.details_url.clone()));
                                }
                                if layout_mode != RowLayoutMode::Compact {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if row.rating > 0.0 && row.rating_count > 0 {
                                                ui.label(
                                                    RichText::new(format!("★ {:.1}", row.rating))
                                                        .size(10.5)
                                                        .color(palette.muted),
                                                );
                                            }
                                            if row.installs > 0 {
                                                ui.label(
                                                    RichText::new(format_install_count(
                                                        row.installs,
                                                    ))
                                                    .size(10.5)
                                                    .color(palette.muted),
                                                );
                                            }
                                        },
                                    );
                                }
                            });

                            ui.add(
                                egui::Label::new(
                                    RichText::new(&row.description)
                                        .color(palette.muted)
                                        .size(11.5),
                                )
                                .truncate(),
                            );

                            ui.horizontal(|ui| {
                                let pub_label = if row.verified_publisher {
                                    format!("✓ {}", row.publisher_display_name)
                                } else {
                                    row.publisher_display_name.clone()
                                };
                                let btn_reserve = if present { 66.0 } else { 58.0 };
                                let pub_w = (ui.available_width() - btn_reserve).max(24.0);
                                ui.add_sized(
                                    [pub_w, 18.0],
                                    egui::Label::new(RichText::new(pub_label).size(11.0).color(
                                        if row.verified_publisher {
                                            palette.accent_bright
                                        } else {
                                            palette.muted
                                        },
                                    ))
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "{} · v{} · {} installs",
                                    row.id,
                                    row.version,
                                    format_install_count(row.installs)
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if present {
                                            ui.label(
                                                RichText::new("Installed")
                                                    .size(10.5)
                                                    .color(palette.muted),
                                            );
                                        } else if ui
                                            .add_enabled(
                                                self.installation.is_none() && root.is_some(),
                                                egui::Button::new(
                                                    RichText::new("Install")
                                                        .size(11.0)
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(palette.button),
                                            )
                                            .clicked()
                                        {
                                            install = Some((row.id.clone(), row.version.clone()));
                                        }
                                    },
                                );
                            });
                        });
                    });
                });

            if row_resp.response.hovered() {
                ui.painter().rect_stroke(
                    row_resp.response.rect.shrink(1.0),
                    Rounding::same(4.0),
                    Stroke::new(1.0_f32, palette.border),
                );
            }
        }

        if self.more && !self.busy && self.error.is_none() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                if ui.button("Show more").clicked() {
                    self.page += 1;
                    self.request(ui.ctx().clone());
                }
            });
        }

        if let Some((id, details_url)) = open_detail {
            self.selected_id = Some(id.clone());
            if let Some(url) = details_url {
                if !self.readme_cache.contains_key(&id)
                    && self.readme_loading.as_deref() != Some(&id)
                {
                    self.request_details(ui.ctx().clone(), id, url);
                }
            }
        }

        if let (Some((id, version)), Some(root)) = (install, root) {
            self.start_install(ui.ctx().clone(), id, version, root);
        }
    }

    fn start_install(&mut self, ctx: egui::Context, id: String, version: String, root: PathBuf) {
        let (tx, rx) = channel();
        self.installation = Some(rx);
        self.notice = Some(format!("Installing {id}…"));
        std::thread::spawn(move || {
            let result = gallery::package(&id, &version)
                .and_then(|bytes| {
                    dardcor_extensions::install::install_checked(
                        &bytes,
                        &root,
                        Some((&id, &version)),
                    )
                })
                .map(|ext| {
                    if ext.manifest.runs_code() {
                        format!(
                            "{} installed. JavaScript entry points cannot run in this build.",
                            ext.id
                        )
                    } else {
                        format!("Installed {}", ext.id)
                    }
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn render_detail_view(
        &mut self,
        ui: &mut egui::Ui,
        row: &Listing,
        installed: &[dardcor_extensions::InstalledExtension],
        root: Option<PathBuf>,
        palette: &ThemePalette,
    ) {
        let present = installed.iter().any(|e| e.id.eq_ignore_ascii_case(&row.id));
        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                if ui
                    .button(RichText::new("← Back to Extensions").size(11.5))
                    .clicked()
                {
                    self.selected_id = None;
                    return;
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    paint_extension_icon_box(ui, self.textures.get(&row.id), 52.0, palette);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&row.title)
                                .size(14.0)
                                .color(if palette.dark {
                                    Color32::WHITE
                                } else {
                                    palette.text
                                })
                                .strong(),
                        );
                        ui.label(RichText::new(&row.id).size(11.0).color(palette.muted));
                        let pub_line = if row.verified_publisher {
                            format!("✓ {} · v{}", row.publisher_display_name, row.version)
                        } else {
                            format!("{} · v{}", row.publisher_display_name, row.version)
                        };
                        ui.label(
                            RichText::new(pub_line)
                                .size(11.0)
                                .color(palette.accent_bright),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if row.installs > 0 {
                        ui.label(
                            RichText::new(format!(
                                "{} installs",
                                format_install_count(row.installs)
                            ))
                            .size(11.0)
                            .color(palette.muted),
                        );
                    }
                    if row.rating > 0.0 {
                        ui.label(
                            RichText::new(format!("★ {:.1} ({})", row.rating, row.rating_count))
                                .size(11.0)
                                .color(palette.muted),
                        );
                    }
                    for cat in row.categories.iter().take(3) {
                        egui::Frame::none()
                            .fill(palette.elevated)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(3.0))
                            .inner_margin(egui::Margin::symmetric(5.0, 1.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(cat).size(10.0).color(palette.muted));
                            });
                    }
                });
                ui.add_space(6.0);
                if present {
                    ui.label(
                        RichText::new("Installed")
                            .size(11.5)
                            .color(palette.accent_bright),
                    );
                } else if let Some(root) = root {
                    if ui
                        .add_enabled(
                            self.installation.is_none(),
                            egui::Button::new(
                                RichText::new("Install").size(11.5).color(Color32::WHITE),
                            )
                            .fill(palette.button),
                        )
                        .clicked()
                    {
                        self.start_install(
                            ui.ctx().clone(),
                            row.id.clone(),
                            row.version.clone(),
                            root,
                        );
                    }
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                if !row.description.is_empty() {
                    ui.label(
                        RichText::new(&row.description)
                            .size(12.0)
                            .color(palette.text),
                    );
                    ui.add_space(6.0);
                }
                if let Some(ref repo) = row.repository_url {
                    ui.hyperlink_to(
                        RichText::new("Repository")
                            .size(11.0)
                            .color(palette.accent_bright),
                        repo,
                    );
                    ui.add_space(6.0);
                }
                if self.readme_loading.as_deref() == Some(&row.id) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Loading details...")
                                .size(11.0)
                                .color(palette.muted),
                        );
                    });
                } else if let Some(res) = self.readme_cache.get(&row.id) {
                    match res {
                        Ok(md) => {
                            let preview: String =
                                md.lines().take(60).collect::<Vec<_>>().join("\n");
                            ui.label(RichText::new(preview).size(11.0).color(palette.text));
                        }
                        Err(e) => {
                            ui.label(
                                RichText::new(format!("Details unavailable: {e}"))
                                    .size(10.5)
                                    .color(palette.muted),
                            );
                        }
                    }
                }
            });
    }
}
