fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("assets/app.ico", "1");
    res.set("ProductName", "Rust Cleaner");
    res.set("FileDescription", "Rust Cleaner v3 — Bare-Metal RAM & CPU Optimizer");
    res.set("CompanyName", "VTOS");
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="3.0.0.0" processorArchitecture="*" name="VTOS.RustCleaner" type="win32"/>
  <description>Rust Cleaner Bare-Metal Systems Utility</description>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>"#,
    );
    if let Err(e) = res.compile() {
        println!("cargo:warning=winresource compile skipped: {e}");
    }
}
