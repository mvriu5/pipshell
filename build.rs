fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/pipshell.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/pipshell.ico")
            .set("ProductName", "PipShell")
            .compile()
            .expect("PipShell Windows resources");
    }
}
