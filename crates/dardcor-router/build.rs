/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let editor_assets = manifest_dir
        .parent()
        .unwrap()
        .join("dardcor-editor")
        .join("assets");
    let providers_dir = editor_assets.join("providers");
    let apple_icon_path = editor_assets.join("code-192.png");

    println!("cargo:rerun-if-changed={}", providers_dir.display());
    println!("cargo:rerun-if-changed={}", apple_icon_path.display());

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&providers_dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("png") {
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            entries.push((stem.to_lowercase(), path));
                        }
                    }
                }
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = String::new();
    if apple_icon_path.is_file() {
        let escaped = apple_icon_path
            .canonicalize()
            .unwrap_or(apple_icon_path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push_str(&format!(
            "pub static EMBEDDED_APPLE_ICON: &[u8] = include_bytes!(\"{}\");\n",
            escaped
        ));
    } else {
        out.push_str("pub static EMBEDDED_APPLE_ICON: &[u8] = &[];\n");
    }

    out.push_str("pub static EMBEDDED_PROVIDER_PNGS: &[(&str, &[u8])] = &[\n");
    for (stem, path) in entries {
        let escaped = path
            .canonicalize()
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push_str(&format!(
            "    (\"{}\", include_bytes!(\"{}\")),\n",
            stem, escaped
        ));
    }
    out.push_str("];\n");

    fs::write(out_dir.join("web_assets.rs"), out).unwrap();
}
