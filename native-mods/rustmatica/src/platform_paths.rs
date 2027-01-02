//! Keep iOS user data inside the app's Documents directory.

#[cfg(any(target_os = "ios", test))]
use std::path::Path;
use std::path::PathBuf;

#[cfg(any(target_os = "ios", test))]
fn ios_storage_dir(home: Option<&Path>, game: &Path) -> PathBuf {
    match home.filter(|home| !home.as_os_str().is_empty()) {
        Some(home) => home.join("Documents").join("rustematica"),
        None => game.join("rustematica"),
    }
}

pub(crate) fn storage_dir() -> PathBuf {
    let game = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    #[cfg(target_os = "ios")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        ios_storage_dir(home.as_deref(), &game)
    }
    #[cfg(not(target_os = "ios"))]
    {
        for key in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(key).filter(|value| !value.is_empty()) {
                return crate::state::migrate_legacy_storage(&PathBuf::from(root));
            }
        }
        game.join("rustematica")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ios_uses_documents_and_falls_back_inside_the_game_directory() {
        assert_eq!(
            ios_storage_dir(Some(Path::new("/container")), Path::new("/game")),
            PathBuf::from("/container/Documents/rustematica"),
        );
        assert_eq!(
            ios_storage_dir(None, Path::new("/game")),
            PathBuf::from("/game/rustematica"),
        );
        assert_eq!(
            ios_storage_dir(Some(Path::new("")), Path::new("/game")),
            PathBuf::from("/game/rustematica"),
        );
    }
}
