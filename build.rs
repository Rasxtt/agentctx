fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // Embed the application icon and version metadata in the Windows executables.
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "AgentCTX")
            .set("FileDescription", "AgentCTX");
        res.compile().expect("failed to embed Windows resources");
    }
}
