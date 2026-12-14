/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
mod chat_panel;
mod config;
mod debug_panel;
mod document;
mod explorer;
mod extensions_panel;
mod icons;
mod language_server;
mod overlays;
mod router_view;
mod scm;
mod search;
mod search_panel;
mod terminal;
mod theme;
mod workbench;

use dardcor_router::AppState;
use std::path::PathBuf;
use std::sync::Arc;

pub fn run(path: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    run_with_router(path, AppState::open_default(), 25128)
}

pub fn run_with_router(
    path: Option<PathBuf>,
    router_state: Arc<AppState>,
    router_port: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = match path {
        Some(p) => p,
        None => std::env::current_dir()?,
    };
    let mut editor = workbench::Workbench::open_with_state(&path, router_state, router_port)?;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/code-192.png"))?;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Dardcor Code")
            .with_decorations(false)
            .with_inner_size([1440., 900.])
            .with_min_inner_size([640., 420.])
            .with_icon(icon),
        multisampling: 0,
        ..Default::default()
    };
    eframe::run_native(
        "Dardcor Code",
        options,
        Box::new(move |cc| {
            editor.init_context(&cc.egui_ctx);
            Ok(Box::new(editor))
        }),
    )?;
    Ok(())
}
