//! H.264 encoder choice: GPU first (NVIDIA, Intel, AMD), CPU last.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    Nvenc,
    Qsv,
    Amf,
    X264,
}

impl Encoder {
    /// Probe order. `X264` always works and is the final fallback.
    pub const FALLBACK_ORDER: [Encoder; 4] =
        [Encoder::Nvenc, Encoder::Qsv, Encoder::Amf, Encoder::X264];

    /// ffmpeg encoder name (also the cache key and `ToolStatus.encoder`).
    pub fn name(self) -> &'static str {
        match self {
            Encoder::Nvenc => "h264_nvenc",
            Encoder::Qsv => "h264_qsv",
            Encoder::Amf => "h264_amf",
            Encoder::X264 => "libx264",
        }
    }

    pub fn from_name(n: &str) -> Option<Encoder> {
        Self::FALLBACK_ORDER.into_iter().find(|e| e.name() == n)
    }

    pub fn is_hardware(self) -> bool {
        self != Encoder::X264
    }

    /// Encoders to try at runtime starting from the probed one: the probed
    /// encoder, then the CPU encoder if the probed one is a GPU encoder.
    #[cfg(test)]
    pub fn runtime_chain(self) -> Vec<Encoder> {
        if self.is_hardware() {
            vec![self, Encoder::X264]
        } else {
            vec![self]
        }
    }
}

/// Hardware encoder of a GPU by its PCI vendor id (DXGI `VendorId`).
pub fn for_vendor(vendor: u32) -> Option<Encoder> {
    match vendor {
        0x10DE => Some(Encoder::Nvenc),
        0x8086 => Some(Encoder::Qsv),
        0x1002 | 0x1022 => Some(Encoder::Amf),
        _ => None,
    }
}

/// First GPU encoder whose test encode succeeded, in fallback order; the CPU
/// encoder (always available in the bundled ffmpeg) when none did.
pub fn pick(mut works: impl FnMut(Encoder) -> bool) -> Encoder {
    Encoder::FALLBACK_ORDER
        .into_iter()
        .filter(|e| e.is_hardware())
        .find(|&e| works(e))
        .unwrap_or(Encoder::X264)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_maps_to_its_own_encoder() {
        assert_eq!(for_vendor(0x10DE), Some(Encoder::Nvenc));
        assert_eq!(for_vendor(0x8086), Some(Encoder::Qsv));
        assert_eq!(for_vendor(0x1002), Some(Encoder::Amf));
        assert_eq!(for_vendor(0x1414), None); // Microsoft Basic Render Driver
    }

    #[test]
    fn gpu_first_cpu_last() {
        assert_eq!(Encoder::FALLBACK_ORDER[0], Encoder::Nvenc);
        assert_eq!(*Encoder::FALLBACK_ORDER.last().unwrap(), Encoder::X264);
    }

    #[test]
    fn pick_takes_the_first_that_works_and_stops_probing() {
        let mut tried = Vec::new();
        let e = pick(|e| {
            tried.push(e);
            e == Encoder::Qsv || e == Encoder::X264
        });
        assert_eq!(e, Encoder::Qsv);
        assert_eq!(tried, vec![Encoder::Nvenc, Encoder::Qsv]);
    }

    #[test]
    fn pick_falls_back_to_cpu_without_testing_it() {
        let mut tried = Vec::new();
        let e = pick(|e| {
            tried.push(e);
            false
        });
        assert_eq!(e, Encoder::X264);
        assert_eq!(tried, vec![Encoder::Nvenc, Encoder::Qsv, Encoder::Amf]);
    }

    #[test]
    fn names_round_trip() {
        for e in Encoder::FALLBACK_ORDER {
            assert_eq!(Encoder::from_name(e.name()), Some(e));
        }
        assert_eq!(Encoder::from_name("h265_whatever"), None);
        assert!(Encoder::Amf.is_hardware());
        assert!(!Encoder::X264.is_hardware());
    }

    #[test]
    fn runtime_chain_ends_on_cpu() {
        assert_eq!(
            Encoder::Nvenc.runtime_chain(),
            vec![Encoder::Nvenc, Encoder::X264]
        );
        assert_eq!(Encoder::X264.runtime_chain(), vec![Encoder::X264]);
    }
}
