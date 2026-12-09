//! Audio device lists (cpal). Inputs = microphones, outputs = devices whose
//! sound can be recorded through WASAPI loopback ("sonido del sistema").

use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    /// Device name; also the id stored in settings.
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

fn list(devices: impl Iterator<Item = cpal::Device>, default_name: Option<String>) -> Vec<AudioDevice> {
    let mut out: Vec<AudioDevice> = devices
        .filter_map(|d| d.name().ok())
        .map(|name| AudioDevice { is_default: Some(&name) == default_name.as_ref(), id: name.clone(), name })
        .collect();
    out.dedup_by(|a, b| a.id == b.id);
    out
}

pub fn list_inputs() -> Vec<AudioDevice> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.name().ok());
    host.input_devices().map(|it| list(it, default)).unwrap_or_default()
}

pub fn list_outputs() -> Vec<AudioDevice> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.name().ok());
    host.output_devices().map(|it| list(it, default)).unwrap_or_default()
}

/// First item whose name is exactly `wanted`.
fn find_named<T>(items: impl Iterator<Item = T>, name_of: impl Fn(&T) -> Option<String>, wanted: &str) -> Option<T> {
    items.into_iter().find(|d| name_of(d).is_some_and(|n| n == wanted))
}

/// The input device called exactly `name`; no fallback to the default.
pub fn input_device_exact(name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let it = host.input_devices().ok()?;
    find_named(it, |d| d.name().ok(), name)
}

/// Resolve a stored device name to an input device (fallback: default).
pub fn input_device(name: Option<&str>) -> Option<cpal::Device> {
    if let Some(d) = name.and_then(input_device_exact) {
        return Some(d);
    }
    cpal::default_host().default_input_device()
}

/// Resolve a stored device name to an output device (fallback: default).
pub fn output_device(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(n) = name {
        if let Ok(mut it) = host.output_devices() {
            if let Some(d) = it.find(|d| d.name().map(|x| x == n).unwrap_or(false)) {
                return Some(d);
            }
        }
    }
    host.default_output_device()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_device_is_matched_exactly() {
        let names = vec!["Micrófono (Realtek)".to_string(), "Headset (WH-1000XM4)".to_string()];
        let name_of = |s: &String| Some(s.clone());
        assert_eq!(find_named(names.iter().cloned(), name_of, "Headset (WH-1000XM4)"), Some("Headset (WH-1000XM4)".to_string()));
        // A partial or differently-cased name is not the chosen device.
        assert_eq!(find_named(names.iter().cloned(), name_of, "Headset"), None);
        assert_eq!(find_named(names.iter().cloned(), name_of, "headset (wh-1000xm4)"), None);
    }

    #[test]
    fn devices_without_a_readable_name_are_skipped() {
        let items = vec![None, Some("A".to_string())];
        assert_eq!(find_named(items.into_iter(), |d| d.clone(), "A"), Some(Some("A".to_string())));
    }
}
