use super::color::{Color, Rgb};
use super::grid::Terminal;
use super::parser::VtProcessor;
use super::snapshot::{compute_speech_delta, ViewportSnapshot};

fn feed(term: &mut Terminal, proc: &mut VtProcessor, s: &str) {
    proc.advance(term, s.as_bytes());
}

#[test]
fn test_top_line_never_dropped_and_exact_row_indices() {
    let mut term = Terminal::new(40, 5, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "LINE_0_TOP\r\nLINE_1\r\nLINE_2\r\nLINE_3\r\nLINE_4");
    let snap = ViewportSnapshot::from_terminal(&term, 0);

    assert_eq!(snap.line_starts[0], 0);
    assert_eq!(snap.row_strings[0], "LINE_0_TOP");
    assert_eq!(snap.row_strings[4], "LINE_4");

    // Extract line 0 via UTF-16 slice
    let l0 = String::from_utf16(&snap.utf16_text[snap.line_starts[0]..snap.line_text_ends[0]]).unwrap();
    assert_eq!(l0, "LINE_0_TOP");

    // Scroll by 2 lines and ensure new row 0 is LINE_2 (never dropped!)
    feed(&mut term, &mut proc, "\r\nLINE_5\r\nLINE_6");
    let snap2 = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap2.row_strings[0], "LINE_2");
    assert_eq!(snap2.row_strings[4], "LINE_6");
    let l0_after = String::from_utf16(&snap2.utf16_text[snap2.line_starts[0]..snap2.line_text_ends[0]]).unwrap();
    assert_eq!(l0_after, "LINE_2");
}

#[test]
fn test_cjk_korean_wide_chars_and_cursor_utf16_alignment() {
    let mut term = Terminal::new(20, 4, 100);
    let mut proc = VtProcessor::new();
    // "한글ab" -> '한' cols 0..2, '글' cols 2..4, 'a' col 4, 'b' col 5, cursor at col 6
    feed(&mut term, &mut proc, "한글ab");
    assert_eq!(term.cursor.row, 0);
    assert_eq!(term.cursor.col, 6);

    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.row_strings[0], "한글ab");
    // UTF-16: ['한', '글', 'a', 'b'] -> length 4, caret at 4
    assert_eq!(snap.col_to_utf16[0][0], 0); // '한'
    assert_eq!(snap.col_to_utf16[0][1], 0); // spacer of '한'
    assert_eq!(snap.col_to_utf16[0][2], 1); // '글'
    assert_eq!(snap.col_to_utf16[0][4], 2); // 'a'
    assert_eq!(snap.col_to_utf16[0][5], 3); // 'b'
    assert_eq!(snap.caret_utf16, 4);

    // Move cursor backward 2 cols (to 'a' at col 4) and verify exact UTF-16 offset
    feed(&mut term, &mut proc, "\x1b[2D");
    assert_eq!(term.cursor.col, 4);
    let snap2 = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap2.caret_utf16, 2);
    assert_eq!(snap2.utf16_text[snap2.caret_utf16], b'a' as u16);

    // Overwrite second half of '글' (col 3) with 'X': '글' must be cleanly erased, no corrupt half-glyph
    feed(&mut term, &mut proc, "\x1b[1;4HX");
    let snap3 = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap3.row_strings[0], "한 Xab");
}

#[test]
fn test_cursor_in_blank_space_maps_accurately() {
    let mut term = Terminal::new(20, 4, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "hi\x1b[1;10H");
    assert_eq!(term.cursor.row, 0);
    assert_eq!(term.cursor.col, 9);
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    // Caret must sit at offset 9 on row 0, not collapsed to offset 2!
    assert_eq!(snap.caret_utf16, 9);
    assert_eq!(snap.row_of_offset(snap.caret_utf16), 0);
}

#[test]
fn test_pending_wrap_decawm() {
    let mut term = Terminal::new(5, 3, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "ABCDE");
    // Should still be on row 0 col 4 with pending_wrap = true
    assert_eq!(term.cursor.row, 0);
    assert_eq!(term.cursor.col, 4);
    assert!(term.cursor.pending_wrap);

    // Printing 'F' wraps to row 1 col 0 and advances col to 1
    feed(&mut term, &mut proc, "F");
    assert_eq!(term.cursor.row, 1);
    assert_eq!(term.cursor.col, 1);
    assert!(!term.cursor.pending_wrap);
    assert!(term.screen[0].wrapped);
}

#[test]
fn test_alt_screen_and_cursor_restore() {
    let mut term = Terminal::new(20, 4, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "Primary\x1b[2;5H");
    assert_eq!((term.cursor.row, term.cursor.col), (1, 4));

    // Enter alt screen (?1049h)
    feed(&mut term, &mut proc, "\x1b[?1049hAltContent");
    assert!(term.in_alt_screen);
    let snap_alt = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap_alt.row_strings[0], "AltContent");

    // Exit alt screen (?1049l) -> restores primary text & cursor
    feed(&mut term, &mut proc, "\x1b[?1049l");
    assert!(!term.in_alt_screen);
    assert_eq!((term.cursor.row, term.cursor.col), (1, 4));
    let snap_pri = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap_pri.row_strings[0], "Primary");
}

#[test]
fn test_scroll_region_decstbm() {
    let mut term = Terminal::new(20, 5, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "HDR\r\nA\r\nB\r\nC\r\nFTR");
    // Set scroll region to rows 2..4 (1-based)
    feed(&mut term, &mut proc, "\x1b[2;4r\x1b[4;1H\nD");
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.row_strings[0], "HDR");
    assert_eq!(snap.row_strings[1], "B");
    assert_eq!(snap.row_strings[2], "C");
    assert_eq!(snap.row_strings[3], "D");
    assert_eq!(snap.row_strings[4], "FTR");
}

#[test]
fn test_sgr_truecolor_and_256() {
    let mut term = Terminal::new(20, 2, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "\x1b[38;2;10;20;30;48;5;200mZ\x1b[0m");
    let cell = &term.screen[0].cells[0];
    assert_eq!(cell.c, 'Z');
    assert_eq!(cell.fg, Color::Rgb(Rgb::new(10, 20, 30)));
    assert_eq!(cell.bg, Color::Indexed(200));
}

#[test]
fn test_speech_delta_and_bounded_viewport_under_massive_output() {
    let mut term = Terminal::new(80, 24, 5000);
    let mut proc = VtProcessor::new();

    // Simulate 10,000 lines of massive output
    let mut chunk = String::new();
    for i in 0..10_000 {
        chunk.push_str(&format!("Build log line number {:05}\r\n", i));
    }
    feed(&mut term, &mut proc, &chunk);

    // ViewportSnapshot MUST remain strictly O(viewport), NOT 10,000 lines!
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.rows, 24);
    assert!(snap.utf16_text.len() < 4096, "UIA doc must stay compact");
    assert_eq!(term.scrollback.len(), 5000);

    // Now test clean incremental speech delta after massive output settles
    feed(&mut term, &mut proc, "Build succeeded in 1.2s\r\n");
    let snap2 = ViewportSnapshot::from_terminal(&term, 0);
    let delta = compute_speech_delta(&snap, &snap2, None);
    assert!(delta.text_changed);
    assert!(delta.text.contains("Build succeeded in 1.2s"));
}

#[test]
fn test_dec_special_graphics_dsr_and_split_utf8() {
    let mut term = Terminal::new(30, 5, 100);
    let mut proc = VtProcessor::new();

    // DEC Special Graphics box drawing: lqqk -> ┌──┐
    feed(&mut term, &mut proc, "\x1b(0lqqk\x1b(B");
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.row_strings[0], "┌──┐");

    // DSR cursor position report (CSI 6 n)
    feed(&mut term, &mut proc, "\x1b[3;7H\x1b[6n");
    let resps = term.take_responses();
    assert_eq!(resps, vec![b"\x1b[3;7R".to_vec()]);

    // Split multi-byte UTF-8 ("가나다") across 1-byte chunks
    let korean = "가나다".as_bytes();
    for b in korean {
        proc.advance(&mut term, &[*b]);
    }
    let snap2 = ViewportSnapshot::from_terminal(&term, 0);
    assert!(snap2.row_strings[2].ends_with("가나다"));
}

#[test]
fn test_insert_delete_chars_and_lines() {
    let mut term = Terminal::new(10, 4, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "ABCDE\x1b[1;3H\x1b[2@");
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.row_strings[0], "AB  CDE");

    // Delete 2 chars at col 3 (1-based)
    feed(&mut term, &mut proc, "\x1b[2P");
    let snap2 = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap2.row_strings[0], "ABCDE");
}

#[test]
fn test_synchronized_output_and_bracketed_paste_modes() {
    let mut term = Terminal::new(20, 4, 100);
    let mut proc = VtProcessor::new();
    feed(&mut term, &mut proc, "\x1b[?2026h\x1b[?2004h");
    assert!(term.modes.synchronized_output);
    assert!(term.modes.bracketed_paste);
    feed(&mut term, &mut proc, "\x1b[?2026l\x1b[?2004l");
    assert!(!term.modes.synchronized_output);
    assert!(!term.modes.bracketed_paste);
}

#[test]
fn test_osc_window_titles_semicolon_st_and_title_stack() {
    let mut term = Terminal::new(40, 5, 100);
    let mut proc = VtProcessor::new();

    // OSC 0 with semicolon inside title (BEL terminated)
    feed(&mut term, &mut proc, "\x1b]0;user@prod: /var/log; tail\x07");
    assert_eq!(term.effective_title(), "user@prod: /var/log; tail");

    // Push title (CSI 22;2t), set new OSC 2 (ST terminated), then pop (CSI 23;2t)
    feed(&mut term, &mut proc, "\x1b[22;2t\x1b]2;vim notes.txt\x1b\\");
    assert_eq!(term.effective_title(), "vim notes.txt");

    // OSC 1 (icon only) must NOT clobber OSC 2 window title
    feed(&mut term, &mut proc, "\x1b]1;icon-only\x07");
    assert_eq!(term.effective_title(), "vim notes.txt");

    // Pop title restores previous SSH title
    feed(&mut term, &mut proc, "\x1b[23;2t");
    assert_eq!(term.effective_title(), "user@prod: /var/log; tail");

    // Snapshot carries exact effective title
    let snap = ViewportSnapshot::from_terminal(&term, 0);
    assert_eq!(snap.title, "user@prod: /var/log; tail");
}

#[test]
fn test_pending_responses_capped_and_live_scrollback_trim() {
    use super::grid::MAX_PENDING_RESPONSES;

    let mut term = Terminal::new(20, 3, 100);
    let mut proc = VtProcessor::new();

    // Flood DSR (CSI 6 n) 200 times -> queue must stay capped at MAX_PENDING_RESPONSES
    let flood = "\x1b[6n".repeat(200);
    feed(&mut term, &mut proc, &flood);
    let resps = term.take_responses();
    assert_eq!(resps.len(), MAX_PENDING_RESPONSES);

    // Push 30 lines into scrollback, then shrink max_scrollback live to 10
    for i in 0..35 {
        feed(&mut term, &mut proc, &format!("row-{:02}\r\n", i));
    }
    assert!(term.scrollback_len() >= 30);
    term.set_max_scrollback(10);
    assert_eq!(term.scrollback_len(), 10);
}

