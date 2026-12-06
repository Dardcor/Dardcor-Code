/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
#![crate_type = "cdylib"]

fn result(bytes: &'static [u8]) -> u64 {
    ((bytes.as_ptr() as u64) << 32) | bytes.len() as u64
}

#[no_mangle]
pub extern "C" fn dardcor_manifest() -> u64 {
    result(br#"{"api":1,"name":"Rust editor probe","commands":[{"id":"probe.document","title":"Check document context"}]}"#)
}

#[no_mangle]
pub extern "C" fn dardcor_alloc(len: u32) -> *mut u8 {
    Box::leak(vec![0; len as usize].into_boxed_slice()).as_mut_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn dardcor_run(ptr: *const u8, len: u32) -> u64 {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    if bytes.windows(5).any(|part| part == b"hello") {
        result(br#"{"message":"Received document text"}"#)
    } else {
        result(br#"{"error":"Document did not contain hello"}"#)
    }
}
