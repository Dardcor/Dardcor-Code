/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use dardcor_storage::StorageDatabase;

pub struct DardcorCoreEngine {
    pub storage: StorageDatabase,
}

impl DardcorCoreEngine {
    pub fn new_in_memory() -> Result<Self, Box<dyn std::error::Error>> {
        let storage = StorageDatabase::open_in_memory()?;

        Ok(Self { storage })
    }
}
