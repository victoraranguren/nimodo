use crate::core::theme::ThemeId;

/// Unified VS Code-style workbench actions (100% modeless).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    // Text input & editing
    InsertChar(char),
    InsertNewline,
    Backspace,
    Delete,
    DeleteWordBack,
    DeleteWordForward,
    Indent,
    Outdent,
    ToggleComment,
    MoveLineUp,
    MoveLineDown,
    DuplicateLineDown,
    DeleteLine,

    // Cursor navigation (select = Shift held)
    MoveLeft { select: bool },
    MoveRight { select: bool },
    MoveUp { select: bool },
    MoveDown { select: bool },
    MoveWordLeft { select: bool },
    MoveWordRight { select: bool },
    MoveLineStart { select: bool },
    MoveLineEnd { select: bool },
    MoveDocStart { select: bool },
    MoveDocEnd { select: bool },
    PageUp { select: bool },
    PageDown { select: bool },

    // Selection, clipboard & history
    SelectAll,
    SelectWord,
    ClearExtraCursors,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,

    // File & tabs
    NewFile,
    Save,
    SaveAll,
    CloseTab,
    NextTab,
    PrevTab,
    ToggleSplitEditor,
    FocusOtherSplit,

    // Workbench views & modals
    ToggleSidebar,
    FocusExplorer,
    FocusEditor,
    ToggleTerminal,
    ToggleProblems,
    RunLinter,
    TriggerCompletion,
    ShowHover,
    GoToDefinition,
    JumpBack,
    OpenExtensions,
    OpenGitDiff,
    OpenFileGitDiff,
    NextGitHunk,
    PrevGitHunk,
    ToggleGitBlame,
    ToggleBlockchainMode,
    OpenBlockchainPanel,
    ExportAuditReport,
    OpenQuickOpen,
    OpenGlobalSearch,
    OpenCommandPalette,
    OpenThemePicker,
    OpenFind,
    OpenReplace,
    OpenGoToLine,
    OpenShortcutsHelp,
    NewExplorerFile,
    NewExplorerFolder,
    RefreshExplorer,

    // Preferences
    ToggleWordWrap,
    ToggleErrorLens,
    CycleIconMode,
    NextTheme,
    SetTheme(ThemeId),
    ApplyCustomTheme(std::path::PathBuf, String),

    // App lifecycle
    Quit,
    ForceQuit,
}
