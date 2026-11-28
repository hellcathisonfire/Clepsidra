fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        // English strings are the msgids; translations live in translations/<lang>/LC_MESSAGES/clepsidra.po
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=translations");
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
