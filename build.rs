fn main() {
    winresource::WindowsResource::new()
        .set_icon("ImageZipMerger.ico")
        .compile()
        .unwrap();
}
