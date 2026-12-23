use std::path::PathBuf;

use thiserror::Error;

/// Domain-level errors for novim subsystems.
#[derive(Debug, Error)]
pub enum NovimError {
    #[error("failed to read or write '{path}': {source}")]
    FileIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to start integrated terminal: {0}")]
    TerminalSpawn(String),
}
