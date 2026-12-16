use crate::models::selection::Direction;
use crate::models::DirEntry;

#[derive(Debug, Clone)]
pub enum Message {
    Navigate(Direction),
    EnterDirectory,
    GoUp,
    ToggleFiles,
    ToggleSize,
    Inspect,
    ScanComplete(DirEntry),
    ScanError(String),
    OpenShell,
    Refresh,
    Quit,
}
