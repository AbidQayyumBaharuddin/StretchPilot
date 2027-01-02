fn main() {
    println!("cargo:rerun-if-changed=../Pilot.ico");
    winres::WindowsResource::new()
        .set_icon("../Pilot.ico")
        .set("FileDescription", "StretchPilot for VALORANT")
        .set("ProductName", "StretchPilot")
        // Without this, Windows gives our questions the square buttons of Windows 95.
        .set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><dependency><dependentAssembly>
<assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
</dependentAssembly></dependency></assembly>"#)
        .compile().expect("Compile dashboard icon");
}
