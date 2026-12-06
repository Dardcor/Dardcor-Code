/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub devtools: bool,
    pub target_url: String,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Dardcor Code v1.0.1".to_string(),
            width: 1280,
            height: 800,
            resizable: true,
            devtools: false,
            target_url: "http://127.0.0.1:25128".to_string(),
        }
    }
}
