fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/clepsidra.ico");
        res.set("ProductName", "Clepsidra");
        res.set("FileDescription", "Clepsidra");
        res.set("CompanyName", "Hellcath");
        res.set("LegalCopyright", "Made by Hellcath");
        let _ = res.compile();
    }
}
