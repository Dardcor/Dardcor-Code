/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/providers");
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let providers_dir = manifest_dir.join("assets").join("providers");
    let mut entries = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&providers_dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("png") {
                if let (Some(stem), Some(file_name)) = (
                    path.file_stem().and_then(|s| s.to_str()),
                    path.file_name().and_then(|s| s.to_str()),
                ) {
                    println!("cargo:rerun-if-changed=assets/providers/{file_name}");
                    entries.push((stem.to_string(), file_name.to_string()));
                }
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = String::from("pub static PROVIDER_PNG_ASSETS: &[(&str, &[u8])] = &[\n");
    for (stem, file_name) in entries {
        out.push_str(&format!(
            "    ({stem:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/providers/{file_name}\"))),\n"
        ));
    }
    out.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("provider_assets.rs"), out).unwrap();
}
