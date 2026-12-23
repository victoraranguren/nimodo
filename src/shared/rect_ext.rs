use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Returns true if `(col, row)` falls inside `rect`.
pub fn contains_point(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

/// Returns a centered floating modal rectangle sized by percentages of `area`.
pub fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

/// Returns a VS Code-style top-anchored floating modal (used by Command Palette / Go to Line).
pub fn top_centered_rect(max_width: u16, height: u16, area: Rect) -> Rect {
    let width = max_width
        .min(area.width.saturating_sub(4))
        .max(20.min(area.width));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area
        .y
        .saturating_add(2)
        .min(area.y + area.height.saturating_sub(1));
    let clamped_height = height.min(area.height.saturating_sub(y.saturating_sub(area.y)));
    Rect::new(x, y, width, clamped_height)
}
