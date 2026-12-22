//! Writes the representative synthetic workspace into a new folder, to look at the v3 screen
//! without real data: `mise run desktop:v3:fixture <dir>`, then start the app with
//! `RADIORA_V3_DATA_DIR=<dir>`. Refuses a folder that already holds a workspace.

use radiora_infra::workspace::fixture;
use std::error::Error;
use std::path::PathBuf;

/// Same name as `DATABASE_FILE` of the desktop host.
const DATABASE_FILE: &str = "workspace.db";

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: write_fixture <dir>")?,
    );
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(DATABASE_FILE);
    if path.exists() {
        return Err(format!("{} already exists", path.display()).into());
    }
    fixture::representative(&path)?;
    println!("wrote {}", path.display());
    Ok(())
}
