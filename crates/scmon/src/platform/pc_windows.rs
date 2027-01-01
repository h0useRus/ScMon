//! What the computer and the game's process use, on Windows. Nothing here needs an administrator
//! or looks into the game: the same counters the Task Manager shows. The process is opened with
//! the right to ask for its times and memory only.

use std::time::Duration;

use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID,
    D3DKMT_QUERYADAPTERINFO, D3DKMT_SEGMENTSIZEINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid,
    D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_GETSEGMENTSIZE,
    KMTQUERYADAPTERINFOTYPE,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, LUID};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{
    GetSystemTimeAsFileTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{PCWSTR, w};

use super::{GameReading, GpuReading, PcReading, gpu_engines};

/// In units of 100 ns.
fn time(t: FILETIME) -> Duration {
    let ticks = (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Duration::from_nanos(ticks.saturating_mul(100))
}

pub struct PcProbe {
    /// `None` where the system has no such counters.
    gpu: Option<GpuCounters>,
}

impl PcProbe {
    /// Opening the counters takes a quarter of a second: on a thread of its own.
    pub fn new() -> Self {
        Self {
            gpu: GpuCounters::open(),
        }
    }

    pub fn read(&mut self, game: Option<u32>) -> PcReading {
        PcReading {
            cpu: cpu(),
            memory: memory(),
            // SAFETY: no arguments.
            uptime: Some(Duration::from_millis(unsafe { GetTickCount64() })),
            game: game.and_then(process),
            gpu: self
                .gpu
                .as_ref()
                .map_or_else(GpuReading::default, |g| g.read(game)),
        }
    }
}

fn cpu() -> Option<(Duration, Duration)> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: three structs to fill.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // The kernel's time has the idle one in it.
    let total = time(kernel) + time(user);
    Some((total.saturating_sub(time(idle)), total))
}

fn memory() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a struct of the size given.
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some((
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
    ))
}

fn process(pid: u32) -> Option<GameReading> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the handle is closed again here; the buffers have the sizes given.
    let (asked, now) = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let asked = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user)
            .and_then(|()| GetProcessMemoryInfo(h, &mut counters, counters.cb));
        let _ = CloseHandle(h);
        (asked, GetSystemTimeAsFileTime())
    };
    asked.ok()?;
    Some(GameReading {
        cpu_time: time(kernel) + time(user),
        memory: counters.WorkingSetSize as u64,
        running: time(now).saturating_sub(time(created)),
    })
}

struct GpuCounters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, closed once.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl GpuCounters {
    fn open() -> Option<Self> {
        let mut g = Self {
            query: PDH_HQUERY::default(),
            engines: PDH_HCOUNTER::default(),
            memory: PDH_HCOUNTER::default(),
        };
        // SAFETY: handles to fill; the names are constants. `g` closes the query when it goes.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut g.query) != 0 {
                std::mem::forget(g);
                return None;
            }
            let engines = w!("\\GPU Engine(*)\\Utilization Percentage");
            let memory = w!("\\GPU Adapter Memory(*)\\Dedicated Usage");
            (PdhAddEnglishCounterW(g.query, engines, 0, &mut g.engines) == 0
                && PdhAddEnglishCounterW(g.query, memory, 0, &mut g.memory) == 0)
                .then_some(g)
        }
    }

    /// The load needs two readings: the first has none.
    fn read(&self, game: Option<u32>) -> GpuReading {
        // SAFETY: an open query.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return GpuReading::default();
        }
        let Some(busy) = gpu_engines(&values(self.engines), game) else {
            return GpuReading::default();
        };
        let (high, low) = busy.adapter;
        let name = format!("luid_0x{high:08x}_0x{low:08x}_").to_ascii_lowercase();
        let used: f64 = values(self.memory)
            .iter()
            .filter(|(n, _)| n.to_ascii_lowercase().starts_with(&name))
            .map(|(_, v)| v)
            .sum();
        let mut r = GpuReading {
            load: Some(busy.load),
            game_load: busy.game_load,
            memory_used: Some(used as u64),
            ..Default::default()
        };
        adapter(high, low, &mut r);
        r
    }
}

/// The instances of a counter and their values.
fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: asked for the size first; the buffer is as large as told, and aligned for the items,
    // whose names lie in it.
    unsafe {
        let asked =
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
        if asked != PDH_MORE_DATA {
            return Vec::new();
        }
        let mut buffer = vec![0_u64; (bytes as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let r = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut bytes,
            &mut count,
            Some(items),
        );
        if r != 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            // Valid, or new data.
            .filter(|i| i.FmtValue.CStatus <= 1)
            .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)))
            .collect()
    }
}

/// Memory, temperature, power and fan of a graphics adapter, as far as its driver tells.
fn adapter(high: u32, low: u32, r: &mut GpuReading) {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: LUID {
            LowPart: low,
            HighPart: high as i32,
        },
        ..Default::default()
    };
    // SAFETY: a struct to fill; what is opened is closed below.
    if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.is_err() {
        return;
    }
    let size: Option<D3DKMT_SEGMENTSIZEINFO> = ask(open.hAdapter, KMTQAITYPE_GETSEGMENTSIZE);
    let perf: Option<D3DKMT_ADAPTER_PERFDATA> = ask(open.hAdapter, KMTQAITYPE_ADAPTERPERFDATA);
    let close = D3DKMT_CLOSEADAPTER {
        hAdapter: open.hAdapter,
    };
    // SAFETY: opened above.
    let _ = unsafe { D3DKMTCloseAdapter(&close) };
    r.memory_total = size.map(|s| s.DedicatedVideoMemorySize).filter(|s| *s > 0);
    if let Some(p) = perf {
        // Tenths of a degree, tenths of a percent; 0 where the driver does not tell.
        r.temperature_c = (p.Temperature > 0).then(|| p.Temperature as f32 / 10.0);
        r.power = (p.Power > 0).then(|| p.Power as f32 / 1000.0);
        r.fan_rpm = (p.FanRPM > 0).then_some(p.FanRPM);
    }
}

/// `T` must be the struct that goes with `what`.
fn ask<T: Default>(adapter: u32, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
    let mut data = T::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: what,
        pPrivateDriverData: (&raw mut data).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: an open adapter and a struct of the size given.
    unsafe { D3DKMTQueryAdapterInfo(&mut query) }
        .is_ok()
        .then_some(data)
}
