//! Regenerate the checked-in bindings, or verify them without writing files.
use std::{env, fs, path::Path, process::ExitCode};

use teloxide_codegen::{generate_bindings, read_bindings, SCHEMA};

fn run() -> Result<(), String> {
    let mut check = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--check" => check = true,
            "-h" | "--help" => {
                println!("Usage: cargo run -p teloxide-codegen -- [--check]");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {arg}, see --help")),
        }
    }

    // Render everything before touching any library.
    let bindings = generate_bindings(SCHEMA)?;
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut previous = read_bindings()?;
    for relative in bindings.keys() {
        if !previous.contains_key(relative) && crates.join(relative).exists() {
            return Err(format!(
                "refusing to overwrite a hand-written file: {}",
                relative.display()
            ));
        }
    }
    let mut stale = false;
    for (relative, source) in bindings {
        if previous.remove(&relative).is_some_and(|old| old == source) {
            continue;
        }
        let path = crates.join(&relative);
        if check {
            eprintln!("Out of date: {}", relative.display());
            stale = true;
        } else {
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::write(&path, source).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("Wrote {}", relative.display());
        }
    }
    for relative in previous.keys() {
        if check {
            eprintln!("Obsolete: {}", relative.display());
            stale = true;
        } else {
            fs::remove_file(crates.join(relative))
                .map_err(|e| format!("{}: {e}", relative.display()))?;
            println!("Removed {}", relative.display());
        }
    }
    if stale {
        return Err("Run `cargo run -p teloxide-codegen` and commit the updated bindings.".into());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
