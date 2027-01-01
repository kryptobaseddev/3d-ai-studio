//! Does the work that `studio3d_script::start` left in a folder.
fn main() -> std::io::Result<()> {
    studio3d_script::job(std::env::args().nth(1).unwrap_or_default().as_ref())
}
