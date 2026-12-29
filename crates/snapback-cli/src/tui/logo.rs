//! Deterministic binary logo and title used by the menu header.

/// ASCII bits of the word "Snapback" (64 bits), repeated as needed.
pub const BITS: &str =
    "0101001101101110011000010111000001100010011000010110001101101011";

pub const LOGO_WIDTH: usize = 18;
pub const LOGO_HEIGHT: usize = 9;
pub const TITLE_WIDTH: usize = 47;
pub const TITLE_HEIGHT: usize = 9;
pub const LOGO_TITLE_GAP: usize = 3;
pub const FULL_HEADER_HEIGHT: u16 = 14;
pub const COMPACT_HEADER_HEIGHT: u16 = 4;

const LOGO_PATTERN: [&str; LOGO_HEIGHT] = [
    "..................",
    ".......######.....",
    ".....###....###...",
    "..##.##.##...##...",
    "...######....##...",
    ".....##......##...",
    ".............##...",
    ".....##......##...",
    "..................",
];

/// Title pattern: seven rows of glyphs plus ascender/descender rows.
/// Filled cells are marked `#`; empty cells are `.` (rendered as spaces).
const TITLE_PATTERN: [&str; TITLE_HEIGHT] = [
    ".####...................#.................#....",
    "#.......................#.................#....",
    "#.....####...###..####..####...###...####.#..#.",
    ".###..#...#.....#.#...#.#...#.....#.#.....#.#..",
    "....#.#...#..####.#...#.#...#..####.#.....##...",
    "....#.#...#.#...#.#...#.#...#.#...#.#.....#.#..",
    "####..#...#..####.####..####...####..####.#..#.",
    "..................#............................",
    "..................#............................",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogoCell {
    pub digit: char,
    pub arrow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleCell {
    pub digit: Option<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderMode {
    Full,
    Compact,
}

impl HeaderMode {
    pub fn height(self) -> u16 {
        match self {
            HeaderMode::Full => FULL_HEADER_HEIGHT,
            HeaderMode::Compact => COMPACT_HEADER_HEIGHT,
        }
    }
}

/// Full logo grid. Every cell carries the next bit of [`BITS`] (including
/// background cells); the stream starts at bit 0 for the logo.
pub fn logo_grid() -> Vec<Vec<LogoCell>> {
    let bits: Vec<char> = BITS.chars().collect();
    let mut grid = Vec::with_capacity(LOGO_HEIGHT);
    let mut index = 0usize;
    for row in LOGO_PATTERN {
        let mut cells = Vec::with_capacity(LOGO_WIDTH);
        for marker in row.chars() {
            cells.push(LogoCell {
                digit: bits[index % bits.len()],
                arrow: marker == '#',
            });
            index += 1;
        }
        grid.push(cells);
    }
    grid
}

/// Full title grid. Only filled cells consume bits, starting again at bit 0
/// independently from the logo; empty cells are `None`.
pub fn title_grid() -> Vec<Vec<TitleCell>> {
    let bits: Vec<char> = BITS.chars().collect();
    let mut grid = Vec::with_capacity(TITLE_HEIGHT);
    let mut index = 0usize;
    for row in TITLE_PATTERN {
        let mut cells = Vec::with_capacity(TITLE_WIDTH);
        for marker in row.chars() {
            if marker == '#' {
                cells.push(TitleCell {
                    digit: Some(bits[index % bits.len()]),
                });
                index += 1;
            } else {
                cells.push(TitleCell { digit: None });
            }
        }
        grid.push(cells);
    }
    grid
}

/// Decide between the full binary header and the one-line compact header.
///
/// The full header needs at least 72 columns and 30 rows, must not be forced
/// compact, and must leave room for the screen's essential content plus the
/// footer. Anything else falls back to the compact header.
pub fn choose_header(
    width: u16,
    height: u16,
    content_min_rows: u16,
    footer_rows: u16,
    force_compact: bool,
) -> HeaderMode {
    if force_compact || width < 72 || height < 30 {
        return HeaderMode::Compact;
    }
    let needed = FULL_HEADER_HEIGHT
        .saturating_add(content_min_rows)
        .saturating_add(footer_rows);
    if height >= needed {
        HeaderMode::Full
    } else {
        HeaderMode::Compact
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_is_18_by_9_and_uses_the_ascii_bit_stream_in_order() {
        let grid = logo_grid();
        assert_eq!(grid.len(), 9);
        assert!(grid.iter().all(|row| row.len() == 18));
        let bits: Vec<char> = BITS.chars().collect();
        let mut index = 0usize;
        for row in &grid {
            for cell in row {
                assert_eq!(cell.digit, bits[index % bits.len()]);
                index += 1;
            }
        }
        assert_eq!(index, 162);
        // First row matches the literal bits, including background cells.
        let first: String = grid[0].iter().map(|c| c.digit).collect();
        assert_eq!(first, &BITS[..18]);
        // Arrow cells follow the pattern (row 2 has six in a row).
        assert_eq!(grid[1].iter().filter(|c| c.arrow).count(), 6);
        assert!(!grid[0].iter().any(|c| c.arrow));
    }

    #[test]
    fn title_is_47_columns_wide_with_filled_and_empty_cells() {
        let grid = title_grid();
        assert_eq!(grid.len(), 9);
        assert!(grid.iter().all(|row| row.len() == 47));
        // Row 1: S ".####" + b "#" + k "#" => digits from bits 0..6.
        let first_row_digits: String = grid[0]
            .iter()
            .filter_map(|cell| cell.digit)
            .collect();
        assert_eq!(first_row_digits, "010100");
        // Descender rows only fill the p stem (column 18).
        assert_eq!(grid[7][18].digit, Some('0'));
        assert_eq!(grid[8][18].digit, Some('0'));
        assert!(grid[7].iter().filter(|c| c.digit.is_some()).count() == 1);
        // Gaps between letters stay empty.
        for gap in [5, 11, 17, 23, 29, 35, 41] {
            assert!(grid.iter().all(|row| row[gap].digit.is_none()));
        }
    }

    #[test]
    fn header_choice_respects_size_and_content_height() {
        // 72x30 with the home menu (12 content rows, 2 footer rows) fits full.
        assert_eq!(choose_header(72, 30, 12, 2, false), HeaderMode::Full);
        // Too narrow or too short -> compact.
        assert_eq!(choose_header(71, 30, 12, 2, false), HeaderMode::Compact);
        assert_eq!(choose_header(72, 29, 12, 2, false), HeaderMode::Compact);
        // Large content no longer leaves room for the full logo.
        assert_eq!(choose_header(72, 30, 20, 2, false), HeaderMode::Compact);
        assert_eq!(choose_header(100, 40, 20, 2, false), HeaderMode::Full);
        // Forced compact (command list) always wins.
        assert_eq!(choose_header(120, 50, 1, 2, true), HeaderMode::Compact);
        assert_eq!(HeaderMode::Full.height(), 14);
        assert_eq!(HeaderMode::Compact.height(), 4);
    }
}
