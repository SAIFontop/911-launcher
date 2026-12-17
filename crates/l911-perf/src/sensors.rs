//! Hardware sensors: NVIDIA through NVML (`nvml-wrapper`, loads the driver's `nvml.dll` at runtime,
//! no elevation), CPU and RAM through `sysinfo`.
//!
//! CPU temperature is **not** read: Windows exposes it only through a kernel driver or admin-only WMI;
//! the one ACPI thermal zone on the target laptop reports a constant ~28 °C (findings/perf.md).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub driver: Option<String>,
    pub vram_total_mb: Option<u32>,
    pub power_limit_w: Option<f32>,
    /// NVML available (NVIDIA driver present).
    pub nvml: bool,
    pub cpu_name: String,
    pub ram_total_mb: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct SensorReading {
    pub gpu_temp: Option<f32>,
    pub gpu_util: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub vram_used_mb: Option<u32>,
    pub vram_total_mb: Option<u32>,
    pub cpu_util: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub ram_used_mb: Option<u32>,
    pub ram_total_mb: Option<u32>,
}

pub trait Sensors: Send {
    fn info(&mut self) -> GpuInfo;
    fn read(&mut self) -> SensorReading;
}

pub struct RealSensors {
    nvml: Option<nvml_wrapper::Nvml>,
    sys: sysinfo::System,
}

impl RealSensors {
    pub fn new() -> Self {
        let nvml = match nvml_wrapper::Nvml::init() {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::info!(%e, "NVML not available");
                None
            }
        };
        let mut sys = sysinfo::System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        RealSensors { nvml, sys }
    }
}

impl Default for RealSensors {
    fn default() -> Self {
        Self::new()
    }
}

const MB: u64 = 1024 * 1024;

impl Sensors for RealSensors {
    fn info(&mut self) -> GpuInfo {
        self.sys.refresh_memory();
        self.sys.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
        let cpu_name = self.sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        let ram_total_mb = (self.sys.total_memory() / MB) as u32;
        let Some(nvml) = &self.nvml else {
            return GpuInfo { name: String::new(), vendor: String::new(), nvml: false, cpu_name, ram_total_mb, ..Default::default() };
        };
        let dev = nvml.device_by_index(0).ok();
        GpuInfo {
            name: dev.as_ref().and_then(|d| d.name().ok()).unwrap_or_default(),
            vendor: "NVIDIA".into(),
            driver: nvml.sys_driver_version().ok(),
            vram_total_mb: dev.as_ref().and_then(|d| d.memory_info().ok()).map(|m| (m.total / MB) as u32),
            power_limit_w: dev.as_ref().and_then(|d| d.enforced_power_limit().ok()).map(|mw| mw as f32 / 1000.0),
            nvml: true,
            cpu_name,
            ram_total_mb,
        }
    }

    fn read(&mut self) -> SensorReading {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let mut r = SensorReading {
            cpu_util: Some(self.sys.global_cpu_usage()),
            ram_used_mb: Some((self.sys.used_memory() / MB) as u32),
            ram_total_mb: Some((self.sys.total_memory() / MB) as u32),
            ..Default::default()
        };
        if let Some(dev) = self.nvml.as_ref().and_then(|n| n.device_by_index(0).ok()) {
            use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
            r.gpu_temp = dev.temperature(TemperatureSensor::Gpu).ok().map(|t| t as f32);
            r.gpu_util = dev.utilization_rates().ok().map(|u| u.gpu as f32);
            r.gpu_power_w = dev.power_usage().ok().map(|mw| mw as f32 / 1000.0);
            r.gpu_clock_mhz = dev.clock_info(Clock::Graphics).ok();
            r.mem_clock_mhz = dev.clock_info(Clock::Memory).ok();
            if let Ok(m) = dev.memory_info() {
                r.vram_used_mb = Some((m.used / MB) as u32);
                r.vram_total_mb = Some((m.total / MB) as u32);
            }
        }
        r
    }
}

/// Deterministic sensors for tests and the screenshot mock.
#[derive(Debug, Clone, Default)]
pub struct FakeSensors {
    pub info: GpuInfo,
    pub reading: SensorReading,
}

impl Sensors for FakeSensors {
    fn info(&mut self) -> GpuInfo {
        self.info.clone()
    }
    fn read(&mut self) -> SensorReading {
        self.reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs against the real machine: NVML must answer on an NVIDIA system, sysinfo always.
    #[test]
    fn real_sensors_read_something() {
        let mut s = RealSensors::new();
        let info = s.info();
        assert!(info.ram_total_mb > 0);
        let r = s.read();
        assert!(r.ram_used_mb.unwrap_or(0) > 0);
        if info.nvml {
            assert!(info.vram_total_mb.unwrap_or(0) > 0, "{info:?}");
            assert!(r.gpu_temp.is_some(), "{r:?}");
            eprintln!("gpu: {info:?}\nreading: {r:?}");
        }
    }
}
