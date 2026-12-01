//! Crash-loop protection for shader packs on Android.
//!
//! A device shader pack can abort the process while its pipelines are built or
//! on its first draws, before any recovery code runs. The launcher and the game
//! write a marker naming the selected pack; it is removed only after a stable
//! window of successfully presented frames (or a clean return to the launcher).
//! A marker still present at the next launcher start means the pack may have
//! taken the game down, so it is turned off instead of being launched again.

use std::path::{Path, PathBuf};

/// Written in the game home directory, next to `options.txt`.
pub const PENDING_FILE: &str = "shader-pack.pending";

pub fn pending_path(game_home: &Path) -> PathBuf {
    game_home.join(PENDING_FILE)
}

/// Notes that `pack` is being launched. The name is stored so the recovery
/// message can say which pack was involved.
pub fn mark_pending(game_home: &Path, pack: &str) {
    let pack = pack.trim();
    if pack.is_empty() {
        clear_pending(game_home);
        return;
    }
    let _ = std::fs::write(pending_path(game_home), pack.as_bytes());
}

/// Records how far the launch of the pending pack has got (`compile`, `pipelines`,
/// `install`, ...). A process that dies later leaves that stage behind, so the next
/// launcher run can tell the player *where* the pack took the game down.
pub fn stage(game_home: &Path, stage: &str) {
    let stage = stage.trim();
    if stage.is_empty() {
        return;
    }
    let Some((pack, _)) = pending(game_home) else {
        return;
    };
    let _ = std::fs::write(pending_path(game_home), format!("{pack}\u{1f}{stage}"));
}

/// The pack finished loading (or fell back): a later crash is not its fault.
pub fn clear_pending(game_home: &Path) {
    let path = pending_path(game_home);
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
}

/// Pending pack name and the last stage it reported (`start` when none was written).
pub fn pending(game_home: &Path) -> Option<(String, String)> {
    let raw = std::fs::read_to_string(pending_path(game_home)).ok()?;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let (pack, stage) = raw.split_once('\u{1f}').unwrap_or((raw, "start"));
    let pack = pack.trim();
    (!pack.is_empty()).then(|| (pack.to_owned(), stage.trim().to_owned()))
}

/// Reads and removes the marker of a launch that never finished loading.
pub fn take_pending(game_home: &Path) -> Option<(String, String)> {
    let pending = pending(game_home)?;
    clear_pending(game_home);
    Some(pending)
}

/// Human-readable description of a stage for the launcher's recovery message.
pub fn stage_label(stage: &str) -> &'static str {
    match stage {
        "compile" => "while reading the pack's shaders",
        "pipelines" => "while building the pack's GPU pipelines",
        "install" => "while installing the pack's pipelines",
        "compat" => "while applying shader compatibility",
        "native" => "while loading Horizon's own pack",
        "volt" => "while loading Volt Shaders",
        _ => "while starting the game with the pack",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "horizon-shader-guard-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_pack_marker_is_read_once_and_removed() {
        let home = tmp();
        assert_eq!(pending(&home), None);
        mark_pending(&home, "Complementary");
        assert_eq!(
            pending(&home),
            Some(("Complementary".to_owned(), "start".to_owned()))
        );
        stage(&home, "pipelines");
        assert_eq!(
            take_pending(&home),
            Some(("Complementary".to_owned(), "pipelines".to_owned()))
        );
        assert_eq!(take_pending(&home), None);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn clearing_and_blank_names_leave_no_marker() {
        let home = tmp();
        mark_pending(&home, "   ");
        assert_eq!(pending(&home), None);
        mark_pending(&home, "BSL");
        clear_pending(&home);
        assert_eq!(pending(&home), None);
        let _ = std::fs::remove_dir_all(home);
    }
}
