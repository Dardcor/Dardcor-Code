/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use dardcor_mitm::{MitmProxy, ProxyConfig};
use dardcor_pty::PtyManager;
use dardcor_storage::StorageDatabase;
use std::sync::Arc;

pub struct DardcorCoreEngine {
    pub storage: StorageDatabase,
    pub pty_manager: Arc<PtyManager>,
    pub mitm_proxy: Arc<MitmProxy>,
}

impl DardcorCoreEngine {
    pub fn new_in_memory() -> Result<Self, Box<dyn std::error::Error>> {
        let storage = StorageDatabase::open_in_memory()?;
        let pty_manager = Arc::new(PtyManager::new(65536));
        let mitm_proxy = Arc::new(MitmProxy::new(ProxyConfig::default()));

        Ok(Self {
            storage,
            pty_manager,
            mitm_proxy,
        })
    }
}
