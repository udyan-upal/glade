//! Tokyo Night palette & Boxed border styling constants for `repoview`.

use opentui::style::{BorderStyle, Color};

pub const BORDER_STYLE: BorderStyle = BorderStyle::Rounded;

// Base surfaces
pub const BG: Color = Color::hex(0x131620);
pub const SURFACE: Color = Color::hex(0x181c28);
pub const STATUS_BG: Color = Color::hex(0x10121a);
pub const COMMIT_BG: Color = Color::hex(0x0f121b);

// Text & borders
pub const FG: Color = Color::hex(0xc8d0f5);
pub const MUTED: Color = Color::hex(0x6b7496);
pub const DIM: Color = Color::hex(0x404866);
pub const BORDER: Color = Color::hex(0x272d42);
pub const BORDER_ACTIVE: Color = Color::hex(0x7aa2f7);

// Selection & accents
pub const ACCENT: Color = Color::hex(0x7aa2f7);
pub const ACCENT_FG: Color = Color::hex(0x0f121a);
pub const ACCENT_SOFT: Color = Color::hex(0x1e263b);
pub const SELECT_BG: Color = Color::hex(0x27314e);
pub const SELECT_FG: Color = Color::hex(0xf0f4ff);
pub const SELECT_INACTIVE_BG: Color = Color::hex(0x1f2436);

// Git status colors
pub const GIT_MOD: Color = Color::hex(0xe0af68);
pub const GIT_ADD: Color = Color::hex(0x9ece6a);
pub const GIT_DEL: Color = Color::hex(0xf7768e);
pub const GIT_UNTRACKED: Color = Color::hex(0x7dcfff);

// VS Code-style diff colors (opaque terminal blends over BG #131620)
pub const DIFF_ADD_BG: Color = Color::hex(0x1f2c24);
pub const DIFF_ADD_WORD_BG: Color = Color::hex(0x2f4d35);
pub const DIFF_ADD_GUTTER_BG: Color = Color::hex(0x243a2b);

pub const DIFF_DEL_BG: Color = Color::hex(0x2e1e29);
pub const DIFF_DEL_WORD_BG: Color = Color::hex(0x522839);
pub const DIFF_DEL_GUTTER_BG: Color = Color::hex(0x3e2230);

pub const DIFF_EMPTY_BG: Color = Color::hex(0x171b27);
pub const DIFF_HUNK_BG: Color = Color::hex(0x1b2438);
pub const DIFF_HUNK_FG: Color = Color::hex(0x7dcfff);
pub const DIFF_PEEK_BG: Color = Color::hex(0x141824);

/// Map a compact Git status badge char (`M`, `A`, `D`, `R`, `?`) to its Tokyo Night color.
pub const fn git_status_color(status: char) -> Color {
    match status {
        'M' | 'R' => GIT_MOD,
        'A' => GIT_ADD,
        'D' => GIT_DEL,
        '?' => GIT_UNTRACKED,
        _ => MUTED,
    }
}
