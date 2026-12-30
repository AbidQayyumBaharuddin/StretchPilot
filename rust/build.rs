fn main() {
    println!("cargo:rerun-if-changed=../Pilot.ico");
    winres::WindowsResource::new()
        .set_icon("../Pilot.ico")
        .set("FileDescription", "StretchPilot for VALORANT")
        .compile().expect("Compile dashboard icon");
}
