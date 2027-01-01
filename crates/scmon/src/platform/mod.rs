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

#[cfg_attr(windows, path = "pc_windows.rs")]
#[cfg_attr(target_os = "linux", path = "pc_linux.rs")]
#[cfg_attr(not(any(windows, target_os = "linux")), path = "pc_none.rs")]
mod pc;
pub use pc::PcProbe;
/// On Windows only for its test: there the system tells the same of every maker's card.
#[cfg(any(target_os = "linux", all(test, windows)))]
mod nvml;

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

/// One look at the computer and the game's process.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PcReading {
    /// The time the processor was busy and all its time, of all cores, since any origin.
    pub cpu: Option<(std::time::Duration, std::time::Duration)>,
    /// Used and total, bytes.
    pub memory: Option<(u64, u64)>,
    /// Since the system started.
    pub uptime: Option<std::time::Duration>,
    pub game: Option<GameReading>,
    pub gpu: GpuReading,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameReading {
    pub cpu_time: std::time::Duration,
    pub memory: u64,
    pub running: std::time::Duration,
}

/// The graphics card the game runs on, else the busiest; what its driver does not tell is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpuReading {
    /// 0..1, as the next two.
    pub load: Option<f32>,
    pub game_load: Option<f32>,
    /// Of what the card may draw.
    pub power: Option<f32>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
    pub temperature_c: Option<f32>,
    pub fan_rpm: Option<u32>,
}

/// What Windows' counters say of one adapter.
#[cfg(windows)]
#[derive(Debug, PartialEq)]
struct Busy {
    /// Its LUID, high and low.
    adapter: (u32, u32),
    load: f32,
    game_load: Option<f32>,
}

/// From the counters `pid_16260_luid_0x00000000_0x00017E6C_phys_0_eng_0_engtype_3D` and their
/// percents: each program's share of each engine of each adapter. As in the Task Manager the load
/// is that of the busiest engine.
#[cfg(windows)]
fn gpu_engines(counters: &[(String, f64)], game: Option<u32>) -> Option<Busy> {
    use std::collections::BTreeMap;

    // Of all programs, and of the game.
    type Load = (f64, f64);
    type Adapter = (u32, u32);
    let mut engines = BTreeMap::<(Adapter, &str), Load>::new();
    for (name, percent) in counters {
        let Some((pid, rest)) = name
            .strip_prefix("pid_")
            .and_then(|n| n.split_once("_luid_"))
        else {
            continue;
        };
        let mut parts = rest.splitn(3, '_');
        let mut hex = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
        let (Some(high), Some(low)) = (hex(), hex()) else {
            continue;
        };
        let e = engines
            .entry(((high, low), parts.next().unwrap_or_default()))
            .or_default();
        e.0 += percent;
        if pid.parse().ok() == game && game.is_some() {
            e.1 += percent;
        }
    }
    let mut adapters = BTreeMap::<Adapter, Load>::new();
    for ((adapter, _), (all, own)) in engines {
        let a = adapters.entry(adapter).or_default();
        *a = (a.0.max(all), a.1.max(own));
    }
    let (adapter, (all, own)) = adapters
        .into_iter()
        .max_by(|(_, a), (_, b)| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)))?;
    let ratio = |p: f64| (p / 100.0).clamp(0.0, 1.0) as f32;
    Some(Busy {
        adapter,
        load: ratio(all),
        game_load: game.map(|_| ratio(own)),
    })
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    #[cfg(windows)]
    #[test]
    fn the_busiest_engine_of_the_games_card() {
        let list = [
            (
                "pid_7_luid_0x00000000_0x00017E6C_phys_0_eng_0_engtype_3D",
                60.0,
            ),
            (
                "pid_9_luid_0x00000000_0x00017E6C_phys_0_eng_0_engtype_3D",
                10.0,
            ),
            (
                "pid_7_luid_0x00000000_0x00017E6C_phys_0_eng_3_engtype_Copy",
                5.0,
            ),
            (
                "pid_77_luid_0x00000000_0x0001AAF0_phys_0_eng_0_engtype_3D",
                95.0,
            ),
            ("nonsense", 99.0),
        ]
        .map(|(n, v)| (n.to_string(), v));
        let busy = |game| super::gpu_engines(&list, game).unwrap();
        let b = busy(Some(7));
        assert_eq!(
            (b.adapter, b.load, b.game_load),
            ((0, 0x17E6C), 0.7, Some(0.6))
        );
        let b = busy(None);
        assert_eq!((b.adapter, b.load, b.game_load), ((0, 0x1AAF0), 0.95, None));
        assert!(super::gpu_engines(&[], Some(7)).is_none());
    }

    /// Where the computer has an NVIDIA card its library is read as its header says.
    #[test]
    fn nvidias_library() {
        let name = if cfg!(windows) {
            "nvml.dll"
        } else {
            "libnvidia-ml.so.1"
        };
        if let Some(n) = super::nvml::Nvml::open(name) {
            let r = n.read();
            println!("{r:?}");
            assert!(r.load.is_none_or(|l| l <= 1.0));
            assert!(
                r.memory_used
                    .zip(r.memory_total)
                    .is_some_and(|(a, b)| a <= b)
            );
            assert!(r.temperature_c.is_none_or(|t| (1.0..130.0).contains(&t)));
        }
    }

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
