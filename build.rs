fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/instagram.ico");
        res.compile().expect("Could not embed Instagram application icon");
    }
}
