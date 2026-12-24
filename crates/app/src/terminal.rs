//! Where the program prints. On Windows it is a Windows program (`windows_subsystem = "windows"` in main.rs), so a
//! double click opens no console window. Started from a terminal (cmd, PowerShell, Windows Terminal) it joins that
//! terminal's console: what it prints shows there, and Ctrl+C or closing the terminal quits it, as before. Output given
//! by the program that started it (a pipe or a file: the tests, Git Bash, `> out.txt`) is kept. `--headless` started
//! with neither (a shortcut) gets a console window of its own, as the console program it was.
//!
//! (cmd and PowerShell do not wait for a Windows program: the prompt comes back at once and the program's lines appear
//! under it; `start /wait` in cmd, or a pipe, waits.)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    /// started from a terminal: its console (output given to the program is kept)
    Parent,
    /// no terminal, but output was given (a pipe or a file): printed there
    Given,
    /// `--headless` with neither: a console window of its own
    Own,
    /// the windows alone (a double click): no console at all
    None,
}

/// What the program does: `parent`: the program that started it has a console and this one joined it; `given`: its
/// output or errors go to a pipe or a file it was given.
pub fn choose(parent: bool, given: bool, headless: bool) -> Terminal {
    if parent {
        Terminal::Parent
    } else if given {
        Terminal::Given
    } else if headless {
        Terminal::Own
    } else {
        Terminal::None
    }
}

/// Joins the terminal it was started from, or (`--headless` with no terminal and no output given) opens a console of
/// its own. First thing in `main`, before anything is printed.
#[cfg(windows)]
pub fn attach(headless: bool) -> Terminal {
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    let ok = |h: HANDLE| !h.is_null() && h != INVALID_HANDLE_VALUE;
    let ids = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    unsafe {
        let given = ids.map(|i| GetStdHandle(i));
        let parent = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
        if parent {
            // (joining a console may put its own handles in place of those given: a pipe or a file stays where it was)
            for (i, h) in ids.into_iter().zip(given) {
                if ok(h) {
                    SetStdHandle(i, h);
                }
            }
        }
        let t = choose(parent, ok(given[1]) || ok(given[2]), headless);
        if t == Terminal::Own {
            AllocConsole();
        }
        t
    }
}

/// (a Mac or Linux: the program prints wherever it was started)
#[cfg(not(windows))]
pub fn attach(_headless: bool) -> Terminal {
    Terminal::Given
}
