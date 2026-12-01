//! Prepare a disposable source copy for the legacy mixin source index.
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = args.next().map(PathBuf::from).unwrap_or_else(|| {
        eprintln!("usage: ios-native-modules TEMPORARY_HORIZON_ROOT");
        std::process::exit(2);
    });
    if args.next().is_some() || root.join(".git").exists() {
        eprintln!("ERROR: expected one temporary Horizon source root without .git");
        std::process::exit(2);
    }
    if let Err(error) = horizon_mod_api_gen::materialize_game_modules(&root) {
        eprintln!("ERROR: preparing native mod source modules: {error}");
        std::process::exit(1);
    }
    println!("Prepared Horizon's generated module declarations for native mixins.");
}
