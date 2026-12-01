// coverage:exclude file — 100% terminal I/O (raw mode, alt screen,
// mouse capture, kitty keyboard-protocol push/pop, window title). Untestable
// without a PTY harness; no domain logic lives here. Debt logged
// 2026-05-21 in docs-llm/tui-v2/io-coverage-debt.md (tui-V03).
use crossterm::{
    event::{
        DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, supports_keyboard_enhancement, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{self, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use crate::error::{TuiError, TuiResult};

pub type Tui = Terminal<CrosstermBackend<Stdout>>;

/// Tracks whether `setup` pushed the kitty keyboard-protocol flags so
/// teardown (and the panic hook) pop exactly once. `swap(false)` makes
/// the pop idempotent — teardown then the panic hook is harmless.
static KITTY_PUSHED: AtomicBool = AtomicBool::new(false);

/// `true` once the terminal speaks the kitty keyboard protocol, the only
/// way a Cmd (Super) chord reaches the app.
pub fn reports_cmd_keys() -> bool {
    KITTY_PUSHED.load(Ordering::SeqCst)
}

/// The kitty-protocol probe, asked once per process. The first-run
/// vault picker sets the terminal up before the editor does, and a
/// second probe can lose the terminal's reply to the picker's event
/// reader and read "unsupported".
static KITTY_SUPPORTED: OnceLock<bool> = OnceLock::new();

fn kitty_supported() -> bool {
    *KITTY_SUPPORTED.get_or_init(|| supports_keyboard_enhancement().unwrap_or(false))
}

/// Same once-only guard as [`KITTY_PUSHED`], for the window title.
static TITLE_SET: AtomicBool = AtomicBool::new(false);

/// Saves the caller's window title on the XTWINOPS title stack, then
/// sets ours.
const TITLE_ENTER: &[u8] = b"\x1b[22;2t\x1b]2;httui\x07";

/// Clears the title before popping the stack. Terminals without the
/// title stack (Rex) ignore the pop, so the clear is what drops them
/// back to their default label; terminals with it restore the saved
/// title on the pop.
const TITLE_LEAVE: &[u8] = b"\x1b]2;\x07\x1b[23;2t";

fn leave_title(out: &mut impl Write) {
    if TITLE_SET.swap(false, Ordering::SeqCst) {
        let _ = out.write_all(TITLE_LEAVE);
        let _ = out.flush();
    }
}

/// Switch the terminal into alt screen + raw mode, optionally enabling
/// mouse capture. Returns a [`Terminal`] handle ready for drawing.
pub fn setup(mouse: bool) -> TuiResult<Tui> {
    enable_raw_mode().map_err(|e| TuiError::Terminal(format!("enable_raw_mode: {e}")))?;
    let mut stdout = io::stdout();
    if mouse {
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .map_err(|e| TuiError::Terminal(format!("enter alt screen: {e}")))?;
    } else {
        execute!(stdout, EnterAlternateScreen)
            .map_err(|e| TuiError::Terminal(format!("enter alt screen: {e}")))?;
    }
    let _ = execute!(stdout, EnableBracketedPaste);
    if stdout
        .write_all(TITLE_ENTER)
        .and_then(|()| stdout.flush())
        .is_ok()
    {
        TITLE_SET.store(true, Ordering::SeqCst);
    }
    // Kitty keyboard protocol — when the terminal supports it, lets it
    // disambiguate `Ctrl+Shift+<key>` from `Ctrl+<key>`. Guarded by
    // the support probe: pushing it unconditionally regressed a
    // terminal that reports no support — it half-honored the push and
    // folded `Ctrl+Shift+M` onto `Enter`. Terminals without the
    // protocol keep the legacy scheme; reachable chords there come
    // from config-driven keybindings (`EditorConfig::toggle_mode_key`).
    //
    // Alternate-key reporting makes a shifted chord carry the layout's
    // shifted character (`Alt+Shift+0` → `)` on US, whatever the layout
    // yields elsewhere), the same thing the legacy scheme sends. A
    // terminal that ignores the flag sends the base key, which
    // `input::keynorm::normalize` folds with a US shift map.
    if kitty_supported()
        && execute!(
            stdout,
            PushKeyboardEnhancementFlags(
                KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
            )
        )
        .is_ok()
    {
        KITTY_PUSHED.store(true, Ordering::SeqCst);
    }

    let backend = CrosstermBackend::new(stdout);
    let terminal =
        Terminal::new(backend).map_err(|e| TuiError::Terminal(format!("ratatui new: {e}")))?;
    Ok(terminal)
}

/// Restore the terminal to its previous state. Idempotent — calling twice
/// (e.g. once in normal teardown, once via the panic hook) is harmless.
pub fn teardown(terminal: &mut Tui) -> TuiResult<()> {
    if KITTY_PUSHED.swap(false, Ordering::SeqCst) {
        let _ = execute!(terminal.backend_mut(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(terminal.backend_mut(), DisableBracketedPaste);
    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    );
    leave_title(terminal.backend_mut());
    let _ = terminal.show_cursor();
    Ok(())
}

/// Restore the terminal directly via stdout, without owning a `Terminal`
/// handle. Used by the panic hook, which runs from a context where the
/// `Terminal` value is unreachable.
pub fn restore_raw_stdout() {
    if KITTY_PUSHED.swap(false, Ordering::SeqCst) {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
    leave_title(&mut io::stdout());
}

/// Install a panic hook that restores the terminal *before* the default
/// hook prints the panic message. Without this, panics leave the terminal
/// in raw / alt-screen mode and the trace is unreadable.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_raw_stdout();
        prev(info);
    }));
}
