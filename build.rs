fn main() {
    println!("cargo:rerun-if-env-changed=CUI_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_UI").is_none() || std::env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows") { return; }
    let dir=std::path::PathBuf::from(std::env::var_os("CUI_LIB_DIR").expect("CUI_LIB_DIR missing"));
    for lib in ["cui_bridge","cui"] {
        let file=dir.join(format!("{lib}.lib"));
        assert!(file.is_file(),"missing {}",file.display());
        println!("cargo:rerun-if-changed={}",file.display());
        println!("cargo:rustc-link-lib=static={lib}");
    }
    let resource=dir.join("dotstack.res");
    assert!(resource.is_file(),"missing {}",resource.display());
    println!("cargo:rerun-if-changed={}",resource.display());
    println!("cargo:rustc-link-arg-bin=dotstack={}",resource.display());
    println!("cargo:rustc-link-search=native={}",dir.display());
    for lib in ["user32","gdi32","opengl32","shell32","imm32","dwmapi","comdlg32","ole32","advapi32","uuid"] { println!("cargo:rustc-link-lib=dylib={lib}"); }
}
