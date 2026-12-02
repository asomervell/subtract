use subtract_scene::{Command, MAX_SURFACE_SIZE, Scene};

pub(crate) const INITIAL_SIZE: (i32, i32) = (760, 480);
pub(crate) const MIN_SIZE: (i32, i32) = (320, 200);

const PAPER: u32 = 0xfcfcfa;
const INK: u32 = 0x181817;
const MUTED: u32 = 0x73716c;
const HAIRLINE: u32 = 0xe5e4de;
const SCROLL_THUMB: u32 = 0xd6d4cc;
const FONT_SCALE: u32 = 2;
const GLYPH_SIZE: u32 = 8 * FONT_SCALE;
const ROW_HEIGHT: u32 = 22;
const TOP: u32 = 24;
const GUTTER_WIDTH: u32 = 63;
const LEFT: u32 = GUTTER_WIDTH + 16;
const RIGHT: u32 = 24;
const MAX_ROWS: usize = 256;
const MAX_LINE_BYTES: usize = 256;
// Leave room in the display list's text budget for line numbers.
const MAX_DOCUMENT_BYTES: usize = 7 * 1024;
pub(crate) const MAX_FILE_BYTES: usize = MAX_DOCUMENT_BYTES + MAX_ROWS - 1;

const SAMPLE: &str = "# Workspace notes

## Open questions

- Sketch the window layout.
- Measure scroll and input latency.
- Keep the working document on Linux.

## Working set

- Editor
- Terminal
- Reference

## Tasks

1. Draft the interaction.
2. Open the related files.
3. Run the smallest working example.
4. Check the changed paths.
5. Leave a reproducible note.

## Review checklist

- Try the keyboard path.
- Read the empty state.
- Test at a smaller window size.
- Scroll to the end.
- Close and reopen the workspace.

## Notes

Follow up on the resize behavior after this pass.
";

#[derive(Clone, Copy)]
struct Cursor {
    line: usize,
    column: usize,
}

struct VisualRow<'a> {
    line: usize,
    start: usize,
    text: &'a str,
}

pub(crate) struct Editor {
    size: (i32, i32),
    lines: Vec<String>,
    cursor: Cursor,
    first_row: usize,
    scroll_delta: f64,
    focused: bool,
    shifts: [bool; 2],
    shortcuts: [bool; 6],
}

impl Default for Editor {
    fn default() -> Self {
        Self::with_lines(SAMPLE.split('\n').map(str::to_owned).collect())
    }
}

impl Editor {
    pub(crate) fn from_document(text: &str) -> Result<Self, &'static str> {
        if !text
            .bytes()
            .all(|byte| byte == b'\n' || byte.is_ascii_graphic() || byte == b' ')
        {
            return Err("the editor accepts printable ASCII and LF line endings");
        }
        let mut bytes = 0;
        let mut lines = Vec::new();
        for line in text.split('\n') {
            bytes += line.len();
            if line.len() > MAX_LINE_BYTES || lines.len() == MAX_ROWS || bytes > MAX_DOCUMENT_BYTES
            {
                return Err("the document exceeds 256 lines, 256 bytes per line, or 7 KiB of text");
            }
            lines.push(line.to_owned());
        }
        Ok(Self::with_lines(lines))
    }

    pub(crate) fn document(&self) -> String {
        self.lines.join("\n")
    }

    fn with_lines(lines: Vec<String>) -> Self {
        Self {
            size: INITIAL_SIZE,
            lines,
            cursor: Cursor { line: 0, column: 0 },
            first_row: 0,
            scroll_delta: 0.0,
            focused: false,
            shifts: [false; 2],
            shortcuts: [false; 6],
        }
    }

    pub(crate) fn size(&self) -> (i32, i32) {
        self.size
    }

    pub(crate) fn resize(&mut self, width: i32, height: i32) {
        if width > 0 {
            self.size.0 = width.clamp(MIN_SIZE.0, MAX_SURFACE_SIZE as i32);
        }
        if height > 0 {
            self.size.1 = height.clamp(MIN_SIZE.1, MAX_SURFACE_SIZE as i32);
        }
        self.clamp_scroll();
    }

    pub(crate) fn focus(&mut self, focused: bool) -> bool {
        let changed = self.focused != focused;
        self.focused = focused;
        if !focused {
            self.shifts = [false; 2];
            self.shortcuts = [false; 6];
        }
        changed
    }

    pub(crate) fn click(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() || y < f64::from(TOP) {
            return false;
        }
        let row = self.first_row + ((y - f64::from(TOP)) / f64::from(ROW_HEIGHT)) as usize;
        let cells = ((x - f64::from(LEFT)).max(0.0) / f64::from(GLYPH_SIZE)).round() as usize;
        let Some(row) = self.rows().into_iter().nth(row) else {
            return false;
        };
        self.cursor = Cursor {
            line: row.line,
            column: row.start + cells.min(row.text.len()),
        };
        true
    }

    pub(crate) fn scroll(&mut self, distance: f64) -> bool {
        if !distance.is_finite() {
            return false;
        }
        self.scroll_delta += distance.clamp(-1000.0, 1000.0);
        let steps = (self.scroll_delta / f64::from(ROW_HEIGHT)) as isize;
        self.scroll_delta -= steps as f64 * f64::from(ROW_HEIGHT);
        self.scroll_rows(steps)
    }

    pub(crate) fn key(&mut self, key: u32, pressed: bool) -> bool {
        if let Some(index) = match key {
            42 => Some(0),
            54 => Some(1),
            _ => None,
        } {
            self.shifts[index] = pressed;
            return false;
        }
        if let Some(index) = [29, 56, 97, 100, 125, 126]
            .iter()
            .position(|&code| code == key)
        {
            self.shortcuts[index] = pressed;
            return false;
        }
        if !pressed || self.shortcuts.contains(&true) {
            return false;
        }
        match key {
            14 => self.backspace(),
            28 => self.newline(),
            102 => self.cursor.column = 0,
            103 => self.move_vertical(-1),
            104 => return self.scroll_rows(-(self.rows_visible() as isize)),
            105 => self.move_horizontal(-1),
            106 => self.move_horizontal(1),
            107 => self.cursor.column = self.lines[self.cursor.line].len(),
            108 => self.move_vertical(1),
            109 => return self.scroll_rows(self.rows_visible() as isize),
            111 => self.delete(),
            _ => {
                let Some(letter) = key_char(key, self.shifts.contains(&true)) else {
                    return false;
                };
                if self.lines[self.cursor.line].len() >= MAX_LINE_BYTES
                    || self.lines.iter().map(String::len).sum::<usize>() >= MAX_DOCUMENT_BYTES
                {
                    return false;
                }
                self.lines[self.cursor.line].insert(self.cursor.column, letter);
                self.cursor.column += 1;
            }
        }
        self.reveal_cursor();
        true
    }

    pub(crate) fn scene(&self) -> Scene {
        let (width, height) = (self.size.0 as u32, self.size.1 as u32);
        let rows = self.rows();
        let mut commands = vec![
            rect(0, 0, width, height, PAPER),
            rect(GUTTER_WIDTH, 0, 1, height, HAIRLINE),
        ];
        for (slot, row) in rows
            .iter()
            .skip(self.first_row)
            .take(self.rows_visible())
            .enumerate()
        {
            self.draw_row(row, slot, &mut commands);
        }
        if rows.len() > self.rows_visible() {
            let track = height - 2 * TOP;
            let thumb = (track * self.rows_visible() as u32 / rows.len() as u32).max(18);
            let offset =
                (track - thumb) * self.first_row as u32 / (rows.len() - self.rows_visible()) as u32;
            commands.push(rect(width - 9, TOP + offset, 3, thumb, SCROLL_THUMB));
        }
        Scene {
            width,
            height,
            commands,
        }
    }

    fn draw_row(&self, row: &VisualRow<'_>, slot: usize, commands: &mut Vec<Command>) {
        let y = TOP + slot as u32 * ROW_HEIGHT;
        if row.start == 0 {
            commands.push(text(27, y + 3, 1, MUTED, (row.line + 1).to_string()));
        }
        if !row.text.is_empty() {
            commands.push(text(LEFT, y, FONT_SCALE, INK, row.text.to_owned()));
        }
        let end = row.start + row.text.len();
        let end_is_cursor = self.cursor.column == end && end == self.lines[row.line].len();
        if self.focused
            && row.line == self.cursor.line
            && self.cursor.column >= row.start
            && (self.cursor.column < end || end_is_cursor)
        {
            let x = LEFT + (self.cursor.column - row.start) as u32 * GLYPH_SIZE;
            commands.push(rect(x, y, 2, GLYPH_SIZE, INK));
        }
    }

    fn backspace(&mut self) {
        let Cursor { line, column } = self.cursor;
        if column > 0 {
            self.lines[line].remove(column - 1);
            self.cursor.column -= 1;
        } else if line > 0 && self.lines[line - 1].len() + self.lines[line].len() <= MAX_LINE_BYTES
        {
            let suffix = self.lines.remove(line);
            self.cursor = Cursor {
                line: line - 1,
                column: self.lines[line - 1].len(),
            };
            self.lines[line - 1].push_str(&suffix);
        }
    }

    fn delete(&mut self) {
        let Cursor { line, column } = self.cursor;
        if column < self.lines[line].len() {
            self.lines[line].remove(column);
        } else if line + 1 < self.lines.len()
            && self.lines[line].len() + self.lines[line + 1].len() <= MAX_LINE_BYTES
        {
            let suffix = self.lines.remove(line + 1);
            self.lines[line].push_str(&suffix);
        }
    }

    fn newline(&mut self) {
        if self.lines.len() < MAX_ROWS {
            let suffix = self.lines[self.cursor.line].split_off(self.cursor.column);
            self.cursor.line += 1;
            self.cursor.column = 0;
            self.lines.insert(self.cursor.line, suffix);
        }
    }

    fn move_horizontal(&mut self, step: isize) {
        self.cursor.column = self
            .cursor
            .column
            .saturating_add_signed(step)
            .min(self.lines[self.cursor.line].len());
    }

    fn move_vertical(&mut self, step: isize) {
        let row = self.cursor_row();
        let rows = self.rows();
        let column = self.cursor.column - rows[row].start;
        let next = &rows[row.saturating_add_signed(step).min(rows.len() - 1)];
        self.cursor = Cursor {
            line: next.line,
            column: next.start + column.min(next.text.len()),
        };
    }

    fn rows(&self) -> Vec<VisualRow<'_>> {
        let columns = self.columns();
        let mut rows = Vec::new();
        for (line, text) in self.lines.iter().enumerate() {
            for row in 0..text.len().div_ceil(columns).max(1) {
                let start = row * columns;
                rows.push(VisualRow {
                    line,
                    start,
                    text: &text[start..(start + columns).min(text.len())],
                });
            }
        }
        rows
    }

    fn columns(&self) -> usize {
        ((self.size.0 as u32 - LEFT - RIGHT) / GLYPH_SIZE) as usize
    }

    fn rows_visible(&self) -> usize {
        ((self.size.1 as u32 - 2 * TOP) / ROW_HEIGHT) as usize
    }

    fn cursor_row(&self) -> usize {
        let columns = self.columns();
        self.lines[..self.cursor.line]
            .iter()
            .map(|line| line.len().div_ceil(columns).max(1))
            .sum::<usize>()
            + self
                .cursor
                .column
                .min(self.lines[self.cursor.line].len().saturating_sub(1))
                / columns
    }

    fn clamp_scroll(&mut self) {
        self.first_row = self
            .first_row
            .min(self.rows().len().saturating_sub(self.rows_visible()));
    }

    fn scroll_rows(&mut self, steps: isize) -> bool {
        let prior = self.first_row;
        self.first_row = self.first_row.saturating_add_signed(steps);
        self.clamp_scroll();
        prior != self.first_row
    }

    fn reveal_cursor(&mut self) {
        let row = self.cursor_row();
        if row < self.first_row {
            self.first_row = row;
        } else if row >= self.first_row + self.rows_visible() {
            self.first_row = row + 1 - self.rows_visible();
        }
        self.clamp_scroll();
    }
}

fn rect(x: u32, y: u32, width: u32, height: u32, color: u32) -> Command {
    Command::Rect {
        x,
        y,
        width,
        height,
        color,
    }
}

fn text(x: u32, y: u32, scale: u32, color: u32, text: String) -> Command {
    Command::Text {
        x,
        y,
        scale,
        color,
        text,
    }
}

fn key_char(key: u32, shifted: bool) -> Option<char> {
    let (base, plain, upper) = match key {
        2..=13 => (2, "1234567890-=", "!@#$%^&*()_+"),
        16..=27 => (16, "qwertyuiop[]", "QWERTYUIOP{}"),
        30..=41 => (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
        43..=53 => (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
        57 => return Some(' '),
        _ => return None,
    };
    let row = if shifted { upper } else { plain };
    Some(char::from(row.as_bytes()[(key - base) as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_and_joins_lines_at_the_wayland_caret() {
        let mut editor = Editor::default();
        assert!(editor.key(107, true));
        assert!(editor.key(28, true));
        assert!(!editor.key(42, true));
        assert!(editor.key(30, true));
        assert!(!editor.key(42, false));
        assert!(editor.key(48, true));
        assert!(editor.key(14, true));
        assert_eq!(editor.lines[1], "A");
        assert!(editor.key(102, true));
        assert!(editor.key(14, true));
        assert_eq!(editor.lines[0], "# Workspace notesA");
        editor.scene().validate().expect("valid edited list");
    }

    #[test]
    fn scrolling_and_resizing_change_a_bounded_scene() {
        let mut editor = Editor::default();
        assert!(editor.scroll(96.0));
        assert_eq!(editor.first_row, 4);
        editor.resize(340, 210);
        let scene = editor.scene();
        assert_eq!((scene.width, scene.height), (340, 210));
        assert!(editor.rows().len() > editor.lines.len());
        scene.validate().expect("valid resized list");
    }

    #[test]
    fn large_resize_keeps_visible_edits_in_a_multi_request_scene() {
        let mut editor = Editor::default();
        assert!(!editor.key(125, true));
        assert!(!editor.key(33, true));
        assert!(!editor.key(125, false));
        assert!(editor.key(107, true));
        assert!(editor.key(50, true));
        editor.resize(1216, 736);
        let scene = editor.scene();
        assert_eq!((scene.width, scene.height), (1216, 736));
        assert!(scene.commands.iter().any(|command| {
            matches!(command, Command::Text { text, .. } if text == "# Workspace notesm")
        }));
        scene.validate().expect("valid large resized list");
        let bytes = serde_json::to_vec(&scene).expect("serialize resized list");
        assert!(bytes.len() > subtract_scene::MAX_SCENE_CHUNK_BYTES);
        assert!(bytes.len() <= subtract_scene::MAX_SCENE_BYTES);
    }
}
