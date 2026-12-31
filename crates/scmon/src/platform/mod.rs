//! Desktop integration: single instance, the window in the tray, autostart, the user's
//! environment, memory, updates. Win32 in `windows.rs`, Linux in `linux.rs`; other systems
//! get no-ops (they only have to build).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(any(windows, target_os = "linux")))]
mod none;
#[cfg(not(any(windows, target_os = "linux")))]
pub use none::*;

/// A monitor in the desktop's physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Screen {
    /// Whether `other`, lying over it, hides a part that matters: more than a taskbar does.
    fn covered_by(&self, other: &Screen) -> bool {
        let along = |a: i32, al: i32, b: i32, bl: i32| {
            i64::from((a.saturating_add(al)).min(b.saturating_add(bl)) - a.max(b)).max(0)
        };
        let hidden = along(self.x, self.width, other.x, other.width)
            * along(self.y, self.height, other.y, other.height);
        hidden * 10 > i64::from(self.width) * i64::from(self.height)
    }
}

/// A program's window that is to be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub picture: Screen,
    /// It has the focus.
    pub in_front: bool,
}

/// The title of the overlay's windows: they are found by it.
pub const OVERLAY_TITLE: &str = "ScMon overlay";

/// What the process uses: its working set and the CPU time it has had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub memory: u64,
    pub cpu_time: std::time::Duration,
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    /// The process at the other end of a loopback connection is found: here, this test itself.
    #[test]
    fn finds_the_program_that_connects() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_server_side, seen) = listener.accept().unwrap();
        let exe = super::peer_exe(seen, port).expect("peer found");
        let me = std::env::current_exe().unwrap();
        assert_eq!(
            exe.canonicalize().unwrap(),
            me.canonicalize().unwrap(),
            "{exe:?}"
        );
        // Not a connection to that port: nothing.
        assert!(super::peer_exe(seen, port.wrapping_add(1)).is_none());
    }

    #[test]
    fn only_a_window_over_the_game_covers_it() {
        let at = |x, y, width, height| super::Screen {
            x,
            y,
            width,
            height,
        };
        let game = at(0, 0, 3440, 1440);
        assert!(!game.covered_by(&at(-3440, 0, 3440, 1440)), "next display");
        assert!(!game.covered_by(&at(-8, -8, 0, 0)));
        assert!(!game.covered_by(&at(0, 1392, 3440, 48)), "the taskbar");
        assert!(!game.covered_by(&at(-1700, 0, 1708, 1440)), "its frame");
        assert!(game.covered_by(&at(700, 200, 1300, 760)));
        assert!(game.covered_by(&at(-8, -8, 3456, 1456)));
    }
}
