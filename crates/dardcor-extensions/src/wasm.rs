/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use super::Action;
use serde::Deserialize;
use wasmi::{Config, Engine, Instance, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

pub const MAX_MODULE_BYTES: usize = 8 * 1024 * 1024;
const MAX_RESULT: usize = 4 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Manifest {
    pub name: String,
    pub api: u32,
    pub commands: Vec<CommandInfo>,
}

#[derive(Deserialize)]
pub struct CommandInfo {
    pub title: String,
    pub id: String,
}

pub struct WasmExtension {
    pub manifest: Manifest,
    engine: Engine,
    module: Module,
}

impl WasmExtension {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_MODULE_BYTES {
            return Err("Extension exceeds 8 MiB".into());
        }
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        let module = Module::new(&engine, bytes).map_err(|e| e.to_string())?;
        let (mut store, instance) = instantiate(&engine, &module)?;
        let get = instance
            .get_typed_func::<(), i64>(&store, "dardcor_manifest")
            .map_err(|e| e.to_string())?;
        let result = get.call(&mut store, ()).map_err(|e| e.to_string())?;
        let manifest: Manifest =
            serde_json::from_slice(&read(&store, instance, result, 64 * 1024)?)
                .map_err(|e| e.to_string())?;
        if manifest.api != 1
            || manifest.name.trim().is_empty()
            || manifest.commands.is_empty()
            || manifest.commands.len() > 128
        {
            return Err("Invalid Dardcor extension manifest or unsupported API version".into());
        }
        let mut ids = std::collections::HashSet::new();
        if manifest
            .commands
            .iter()
            .any(|c| c.id.trim().is_empty() || c.title.trim().is_empty() || !ids.insert(&c.id))
        {
            return Err("Extension command IDs must be unique and commands must be named".into());
        }
        instance
            .get_typed_func::<i32, i32>(&store, "dardcor_alloc")
            .map_err(|e| e.to_string())?;
        instance
            .get_typed_func::<(i32, i32), i64>(&store, "dardcor_run")
            .map_err(|e| e.to_string())?;
        Ok(Self {
            manifest,
            engine,
            module,
        })
    }

    pub fn run(&self, command: &str, text: &str, cursor_byte: usize) -> Result<Action, String> {
        if !self.manifest.commands.iter().any(|c| c.id == command) {
            return Err("Unknown extension command".into());
        }
        let input = serde_json::to_vec(
            &serde_json::json!({"command":command,"text":text,"cursor_byte":cursor_byte}),
        )
        .map_err(|e| e.to_string())?;
        let len = i32::try_from(input.len()).map_err(|e| e.to_string())?;
        let (mut store, instance) = instantiate(&self.engine, &self.module)?;
        let allocate = instance
            .get_typed_func::<i32, i32>(&store, "dardcor_alloc")
            .map_err(|e| e.to_string())?;
        let ptr = allocate.call(&mut store, len).map_err(|e| e.to_string())?;
        let mem = instance
            .get_memory(&store, "memory")
            .ok_or("Missing memory export")?;
        mem.write(&mut store, ptr as u32 as usize, &input)
            .map_err(|e| e.to_string())?;
        let run = instance
            .get_typed_func::<(i32, i32), i64>(&store, "dardcor_run")
            .map_err(|e| e.to_string())?;
        let result = run
            .call(&mut store, (ptr, len))
            .map_err(|e| e.to_string())?;
        #[derive(Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum Response {
            Replace(String),
            Message(String),
            Error(String),
        }
        match serde_json::from_slice::<Response>(&read(&store, instance, result, MAX_RESULT)?)
            .map_err(|e| e.to_string())?
        {
            Response::Replace(text) => Ok(Action::Replace(text)),
            Response::Message(msg) => Ok(Action::Message(msg)),
            Response::Error(msg) => Err(msg),
        }
    }
}

fn instantiate(engine: &Engine, module: &Module) -> Result<(Store<StoreLimits>, Instance), String> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(32 * 1024 * 1024)
        .memories(1)
        .tables(1)
        .table_elements(16384)
        .build();
    let mut store = Store::new(engine, limits);
    store.limiter(|s| s);
    store.set_fuel(20_000_000).map_err(|e| e.to_string())?;
    let instance = Linker::new(engine)
        .instantiate(&mut store, module)
        .map_err(|e| e.to_string())?
        .start(&mut store)
        .map_err(|e| e.to_string())?;
    Ok((store, instance))
}

fn read(
    store: &Store<StoreLimits>,
    instance: Instance,
    packed: i64,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let len = packed as u32 as usize;
    let ptr = ((packed as u64) >> 32) as usize;
    if len > limit {
        return Err("Extension output exceeds size limit".into());
    }
    let memory = instance
        .get_memory(store, "memory")
        .ok_or("Missing memory export")?;
    let end = ptr
        .checked_add(len)
        .ok_or("Invalid extension result address")?;
    memory
        .data(store)
        .get(ptr..end)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| "Extension result outside linear memory".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_runs_an_isolated_command() {
        let bytes = wat::parse_str(r#"(module
          (memory (export "memory") 1)
          (data (i32.const 0) "{\22name\22:\22Example\22,\22api\22:1,\22commands\22:[{\22id\22:\22example.run\22,\22title\22:\22Run\22}]}")
          (data (i32.const 256) "{\22message\22:\22ready\22}")
          (func (export "dardcor_manifest") (result i64) i64.const 74)
          (func (export "dardcor_alloc") (param i32) (result i32) i32.const 512)
          (func (export "dardcor_run") (param i32 i32) (result i64) i64.const 1099511627795)
        )"#).unwrap();
        let plugin = WasmExtension::load(&bytes).unwrap();
        assert_eq!(plugin.manifest.name, "Example");
        assert_eq!(
            plugin.run("example.run", "hello", 1).unwrap(),
            super::super::Action::Message("ready".into())
        );
    }
}
