/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=../dardcor-editor/assets/dardcor-code.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../dardcor-editor/assets/dardcor-code.ico");
        res.set("FileDescription", "Dardcor Code");
        res.set("ProductName", "Dardcor Code");
        res.set("CompanyName", "Dardcor Corporation");
        res.set(
            "LegalCopyright",
            "Copyright (c) Dardcor Corporation. All rights reserved.",
        );
        res.set("OriginalFilename", "dardcor-code.exe");
        res.compile()
            .expect("failed to compile Windows resource for dardcor-code");
    }
}
