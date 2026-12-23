use std::env;
use std::path::{Path, PathBuf};

/// Resolves an executable path across `$PATH` plus common package manager bin directories
/// (zero `which` subprocess spawns).
pub fn find_binary(bin: &str) -> Option<PathBuf> {
    if bin.is_empty() {
        return None;
    }
    let direct = Path::new(bin);
    if direct.components().count() > 1 {
        return is_executable_file(direct).then(|| direct.to_path_buf());
    }
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(bin);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }

    // Fallback for GUI terminal launchers that omit Linuxbrew/Homebrew/local bin paths.
    let mut extra_dirs = vec![
        PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        extra_dirs.push(home.join(".local/bin"));
        extra_dirs.push(home.join(".cargo/bin"));
    }
    for dir in extra_dirs {
        let candidate = dir.join(bin);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Pure-Rust executable lookup across `$PATH` and standard bin directories.
pub fn binary_exists(bin: &str) -> bool {
    find_binary(bin).is_some()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_standard_system_binary_without_spawning_which() {
        assert!(binary_exists("sh"));
        assert!(!binary_exists(
            "definitely_nonexistent_nimodo_binary_xyz987"
        ));
    }
}
