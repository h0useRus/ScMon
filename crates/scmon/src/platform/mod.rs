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
}
