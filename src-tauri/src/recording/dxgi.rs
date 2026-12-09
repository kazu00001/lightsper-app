//! Map a `MonitorInfo` to the DXGI (adapter, output) pair `ddagrab` needs.
//!
//! `MonitorInfo.id` is the GDI device name from `MONITORINFOEXW.szDevice`
//! (e.g. `\\.\DISPLAY2`). `DXGI_OUTPUT_DESC.DeviceName` carries the very same
//! GDI name, so we enumerate every adapter (`IDXGIFactory1::EnumAdapters1`) and
//! its outputs (`IDXGIAdapter::EnumOutputs`) and match by name. `ddagrab`'s
//! `output_idx` is the output index *within the adapter that owns its D3D11
//! device*, so the recorder also creates that device on the same adapter
//! (`-init_hw_device d3d11va=dda:<adapter>`; ffmpeg's d3d11va device string
//! is the `EnumAdapters` index). Enumeration order of `EnumDisplayMonitors`
//! (`MonitorInfo.index`) is NOT the DXGI order and is never used for this.

use crate::platform::Rect;

#[derive(Debug, Clone, PartialEq)]
pub struct DxgiOutput {
    pub adapter: u32,
    pub output: u32,
    /// PCI vendor id of the adapter (0x10DE NVIDIA, 0x8086 Intel, 0x1002 AMD).
    pub vendor: u32,
    /// GDI device name, e.g. `\\.\DISPLAY1`.
    pub device_name: String,
    /// Desktop coordinates (physical px).
    pub rect: Rect,
}

/// Find the DXGI output that drives the monitor with GDI name `monitor_id`.
pub fn find_output<'a>(outputs: &'a [DxgiOutput], monitor_id: &str) -> Option<&'a DxgiOutput> {
    outputs
        .iter()
        .find(|o| o.device_name.eq_ignore_ascii_case(monitor_id))
}

/// The cached outputs still describe the desktop: every monitor has an output
/// with the same GDI name AND the same rectangle (rearranging or changing the
/// resolution keeps the names but moves the rects, which would shift the
/// region ddagrab captures).
pub fn cache_is_current(outputs: &[DxgiOutput], monitors: &[(String, Rect)]) -> bool {
    monitors
        .iter()
        .all(|(id, rect)| find_output(outputs, id).is_some_and(|o| o.rect == *rect))
}

/// Every output attached to the desktop, across all adapters.
#[cfg(windows)]
pub fn enumerate() -> Vec<DxgiOutput> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return out;
        };
        let mut ai = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(ai) {
            let vendor = adapter.GetDesc1().map(|d| d.VendorId).unwrap_or(0);
            let mut oi = 0u32;
            while let Ok(output) = adapter.EnumOutputs(oi) {
                if let Ok(d) = output.GetDesc() {
                    if d.AttachedToDesktop.as_bool() {
                        let len = d
                            .DeviceName
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(d.DeviceName.len());
                        let r = d.DesktopCoordinates;
                        out.push(DxgiOutput {
                            adapter: ai,
                            output: oi,
                            vendor,
                            device_name: String::from_utf16_lossy(&d.DeviceName[..len]),
                            rect: Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top),
                        });
                    }
                }
                oi += 1;
            }
            ai += 1;
        }
    }
    out
}

#[cfg(not(windows))]
pub fn enumerate() -> Vec<DxgiOutput> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(adapter: u32, output: u32, name: &str) -> DxgiOutput {
        DxgiOutput {
            adapter,
            output,
            vendor: 0x8086,
            device_name: name.into(),
            rect: Rect::new(0, 0, 1920, 1080),
        }
    }

    #[test]
    fn matches_by_gdi_name_not_by_position() {
        let outs = [o(0, 0, r"\\.\DISPLAY2"), o(0, 1, r"\\.\DISPLAY1")];
        let f = find_output(&outs, r"\\.\DISPLAY1").unwrap();
        assert_eq!((f.adapter, f.output), (0, 1));
    }

    #[test]
    fn output_index_is_per_adapter() {
        // Hybrid laptop: internal panel on the iGPU, HDMI on the dGPU.
        let outs = [o(0, 0, r"\\.\DISPLAY1"), o(1, 0, r"\\.\DISPLAY2")];
        let f = find_output(&outs, r"\\.\DISPLAY2").unwrap();
        assert_eq!((f.adapter, f.output), (1, 0));
    }

    #[test]
    fn cache_goes_stale_when_a_monitor_moves_or_resizes() {
        let outs = [o(0, 0, r"\\.\DISPLAY1")];
        let same = (r"\\.\DISPLAY1".to_string(), Rect::new(0, 0, 1920, 1080));
        assert!(cache_is_current(&outs, &[same]));
        let moved = (r"\\.\DISPLAY1".to_string(), Rect::new(1920, 0, 1920, 1080));
        assert!(!cache_is_current(&outs, &[moved]));
        let resized = (r"\\.\DISPLAY1".to_string(), Rect::new(0, 0, 2560, 1440));
        assert!(!cache_is_current(&outs, &[resized]));
        let missing = (r"\\.\DISPLAY2".to_string(), Rect::new(0, 0, 1920, 1080));
        assert!(!cache_is_current(&outs, &[missing]));
    }

    #[test]
    fn case_insensitive_and_missing() {
        let outs = [o(0, 0, r"\\.\DISPLAY1")];
        assert!(find_output(&outs, r"\\.\display1").is_some());
        assert!(find_output(&outs, r"\\.\DISPLAY9").is_none());
        assert!(find_output(&[], r"\\.\DISPLAY1").is_none());
    }
}
