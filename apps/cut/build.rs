use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::core::PCSTR;

/// Shaders are compiled here, so Cut starts at once and never needs the compiler.
fn shader(name: &str, target: &str) {
    let file = format!("src/shaders/{name}.hlsl");
    println!("cargo:rerun-if-changed={file}");
    println!("cargo:rerun-if-changed=src/shaders/backs.inc");
    let src = std::fs::read_to_string(&file).unwrap().replace("//#backs", &std::fs::read_to_string("src/shaders/backs.inc").unwrap());
    let z = |s: &str| std::ffi::CString::new(s).unwrap();
    let (main, target, label) = (z("main"), z(target), z(name));
    let (mut code, mut errs) = (None, None);
    let r = unsafe {
        D3DCompile(src.as_ptr() as _, src.len(), PCSTR(label.as_ptr() as _), None, None, PCSTR(main.as_ptr() as _), PCSTR(target.as_ptr() as _), 1 << 15, 0, &mut code, Some(&mut errs))
    };
    let bytes = |b: &windows::Win32::Graphics::Direct3D::ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() };
    if r.is_err() {
        panic!("{name}: {}", errs.map(|b| String::from_utf8_lossy(&bytes(&b)).into_owned()).unwrap_or_default());
    }
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join(format!("{name}.cso")), bytes(&code.unwrap())).unwrap();
}
fn main() {
    shader("quad", "vs_5_0");
    shader("glass", "ps_5_0");
    shader("ribbon", "ps_5_0");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "Cut").set("FileDescription", "Cut");
    r.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo><compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility></assembly>"#);
    r.compile().unwrap();
}
