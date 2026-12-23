use std::env;
use std::path::Path;

/// Pure-Rust executable lookup across `$PATH` (zero `which` subprocess spawns).
pub fn binary_exists(bin: &str) -> bool {
    if bin.is_empty() {
        return false;
    }
    let direct = Path::new(bin);
    if direct.components().count() > 1 {
        return is_executable_file(direct);
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if is_executable_file(&candidate) {
            return true;
        }
    }
    false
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
