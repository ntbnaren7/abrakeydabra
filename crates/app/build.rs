//! Gives the Windows programs their icon and manifest. Does nothing on a Mac.

/// Asks for the modern look of buttons and text fields, which Windows
/// otherwise replaces with the one from Windows 95, and for sharp text.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>"#;

fn main() {
    println!("cargo::rerun-if-changed=../../assets/abra.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../assets/abra.ico")
            .set("ProductName", "Abrakeydabra")
            .set("FileDescription", "Abrakeydabra")
            .set_manifest(MANIFEST)
            .compile()
            .expect("could not build the Windows resources");
    }
}
