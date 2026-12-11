fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::args_os()
        .nth(1)
        .ok_or("usage: generate_recorder_protocol <output-directory>")?;
    mapgyver::recording::export_typescript(std::path::PathBuf::from(directory))
}
