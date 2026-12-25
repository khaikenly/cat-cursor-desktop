fn main() {
    let version = env!("CARGO_PKG_VERSION");
    let macros = [format!("VERSION_NUMBERS={},0", version.replace('.', ",")), format!("VERSION_TEXT=\"{version}\"")];
    embed_resource::compile("app.rc", &macros).manifest_required().expect("app.rc");
}
