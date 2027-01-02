//! Drawing with DirectX 12, on Windows: NVIDIA's OpenGL driver (621.24) loses about half a kilobyte
//! with each picture it puts on the screen, several hundred megabytes an hour with a few screens open.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RenderState, WgpuSetup};
use eframe::wgpu;

/// Started again by itself after the graphics card was lost.
pub const AGAIN: &str = "--again";
/// Draw with OpenGL: DirectX was lost soon after the start.
pub const OPENGL: &str = "--opengl";
/// Lost sooner than this, DirectX is not tried again.
const SOON: Duration = Duration::from_secs(30);

pub fn options() -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let WgpuSetup::CreateNew(new) = &mut options.wgpu_options.wgpu_setup {
        new.instance_descriptor.backends = wgpu::Backends::DX12;
        // No debug layer, which takes a few hundred megabytes itself.
        new.instance_descriptor.flags = wgpu::InstanceFlags::empty();
        // The graphics card of the main display, which Windows names first. Never its software
        // renderer: there OpenGL is better.
        new.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            adapters
                .iter()
                .find(|a| {
                    a.get_info().device_type != wgpu::DeviceType::Cpu
                        && surface.is_none_or(|s| a.is_surface_supported(s))
                })
                .cloned()
                .ok_or_else(|| "no graphics card with DirectX 12".to_owned())
        }));
        let usual = new.device_descriptor.clone();
        new.device_descriptor = Arc::new(move |adapter| {
            let mut device = usual(adapter);
            // Else it sets much more aside than a few windows ever need.
            device.memory_hints = wgpu::MemoryHints::MemoryUsage;
            // A window over several displays is wider than the usual 8192.
            device.required_limits.max_texture_dimension_2d =
                adapter.limits().max_texture_dimension_2d;
            device
        });
    }
    options
}

/// After a reset or an update of the graphics driver nothing would be drawn any more: the app
/// starts again then.
pub fn watch(state: &RenderState) {
    let began = Instant::now();
    state.device.set_device_lost_callback(move |why, _| {
        // `Destroyed`: closed by ourselves.
        if why != wgpu::DeviceLostReason::Unknown {
            return;
        }
        let args = again(std::env::args().skip(1), began.elapsed() < SOON);
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(args).spawn();
        }
        std::process::exit(1);
    });
}

/// What the next copy is started with.
fn again(args: impl Iterator<Item = String>, soon: bool) -> Vec<String> {
    let mut args: Vec<String> = args.filter(|a| a != AGAIN).collect();
    args.push(AGAIN.to_owned());
    if soon {
        args.push(OPENGL.to_owned());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_again_as_before() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let first = again(args(&["--screens"]).into_iter(), false);
        assert_eq!(first, ["--screens", AGAIN]);
        let second = again(first.into_iter(), true);
        assert_eq!(second, ["--screens", AGAIN, OPENGL]);
    }
}
