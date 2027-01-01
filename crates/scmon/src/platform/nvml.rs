//! NVIDIA's management library, which comes with its driver: loaded while the program runs, so
//! nothing is missing on a computer without one.

use std::ffi::{c_int, c_uint, c_ulonglong, c_void};

use libloading::{Library, Symbol};

use super::GpuReading;

type Device = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Load {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct Memory {
    total: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

pub struct Nvml {
    lib: Library,
    /// The card with the most memory.
    device: Device,
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: as the library's header declares it; it was started in `open`.
        unsafe {
            if let Ok(end) = self
                .lib
                .get::<unsafe extern "C" fn() -> c_int>(b"nvmlShutdown\0")
            {
                end();
            }
        }
    }
}

impl Nvml {
    pub fn open(name: &str) -> Option<Self> {
        // SAFETY: the driver's library and the functions as its header declares them.
        unsafe {
            let lib = Library::new(name).ok()?;
            let start: Symbol<unsafe extern "C" fn() -> c_int> = lib.get(b"nvmlInit_v2\0").ok()?;
            if start() != 0 {
                return None;
            }
            let mut n = Self {
                lib,
                device: std::ptr::null_mut(),
            };
            let count: c_uint = n.ask_library(b"nvmlDeviceGetCount_v2\0")?;
            let mut best = None;
            for i in 0..count {
                let by_index: Symbol<unsafe extern "C" fn(c_uint, *mut Device) -> c_int> =
                    n.lib.get(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
                let mut device = std::ptr::null_mut();
                if by_index(i, &mut device) != 0 {
                    continue;
                }
                n.device = device;
                let size = n.memory().map_or(0, |m| m.total);
                if best.is_none_or(|(most, _)| size > most) {
                    best = Some((size, device));
                }
            }
            n.device = best?.1;
            Some(n)
        }
    }

    /// # Safety
    /// `name` is a function that fills one `T` and returns 0.
    unsafe fn ask_library<T: Default>(&self, name: &[u8]) -> Option<T> {
        let mut v = T::default();
        // SAFETY: see above.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut T) -> c_int> = self.lib.get(name).ok()?;
            (f(&mut v) == 0).then_some(v)
        }
    }

    /// # Safety
    /// `name` is a function of a device that fills one `T` and returns 0.
    unsafe fn ask<T: Default>(&self, name: &[u8]) -> Option<T> {
        let mut v = T::default();
        // SAFETY: see above; the device is the library's.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(Device, *mut T) -> c_int> =
                self.lib.get(name).ok()?;
            (f(self.device, &mut v) == 0).then_some(v)
        }
    }

    fn memory(&self) -> Option<Memory> {
        // SAFETY: fills the struct of the header.
        unsafe { self.ask(b"nvmlDeviceGetMemoryInfo\0") }
    }

    fn temperature(&self) -> Option<c_uint> {
        let mut t = 0;
        // SAFETY: as in the header; sensor 0 is the chip.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(Device, c_int, *mut c_uint) -> c_int> =
                self.lib.get(b"nvmlDeviceGetTemperature\0").ok()?;
            (f(self.device, 0, &mut t) == 0).then_some(t)
        }
    }

    pub fn read(&self) -> GpuReading {
        // SAFETY: each fills what the header says.
        let (load, draw, limit) = unsafe {
            (
                self.ask::<Load>(b"nvmlDeviceGetUtilizationRates\0"),
                self.ask::<c_uint>(b"nvmlDeviceGetPowerUsage\0"),
                self.ask::<c_uint>(b"nvmlDeviceGetEnforcedPowerLimit\0"),
            )
        };
        let memory = self.memory();
        GpuReading {
            load: load.map(|l| l.gpu as f32 / 100.0),
            game_load: None,
            memory_used: memory.as_ref().map(|m| m.used),
            memory_total: memory.as_ref().map(|m| m.total),
            temperature_c: self.temperature().map(|t| t as f32),
            power: draw
                .zip(limit.filter(|l| *l > 0))
                .map(|(d, l)| d as f32 / l as f32),
            // It tells the fan's share of its speed only.
            fan_rpm: None,
        }
    }
}
