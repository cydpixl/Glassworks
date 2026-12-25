fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=payload.bin");
    // without the packed apps it still builds, and says so when it runs
    let p = std::path::Path::new("payload.bin");
    if !p.exists() {
        std::fs::write(p, 2u32.to_le_bytes().iter().chain(b"[]").copied().collect::<Vec<u8>>()).unwrap();
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "Glassworks").set("FileDescription", "Glassworks");
    // a name with "setup" in it would otherwise make Windows ask for administrator rights at once
    r.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo><compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility><dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency></assembly>"#);
    r.compile().unwrap();
}
