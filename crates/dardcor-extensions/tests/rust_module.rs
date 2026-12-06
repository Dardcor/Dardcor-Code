/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
#[test]
fn executes_compiled_rust_module_when_supplied() {
    let Some(path) = std::env::var_os("DARDCOR_TEST_WASM") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let module = dardcor_extensions::wasm::WasmExtension::load(&bytes).unwrap();
    assert_eq!(
        module.run("probe.document", "hello", 0).unwrap(),
        dardcor_extensions::Action::Message("Received document text".into())
    );
    assert!(module.run("probe.document", "other", 0).is_err());
}
