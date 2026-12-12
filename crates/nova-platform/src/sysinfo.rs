//! Hardware description for diagnostics and the decoder planner.

use nova_core::hwdec::{GpuInfo, GpuVendor, SystemInfo};
use serde_json::Value;

/// Fixed PowerShell script (no user input) that prints one JSON document.
#[cfg(windows)]
const PS_SCRIPT: &str = "$ErrorActionPreference='SilentlyContinue'; @{cpu=(Get-CimInstance Win32_Processor | Select-Object -First 1).Name; ram=(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory; os=(Get-CimInstance Win32_OperatingSystem).Caption; gpus=@(Get-CimInstance Win32_VideoController | Select-Object Name,AdapterRAM,DriverVersion,PNPDeviceID)} | ConvertTo-Json -Depth 4 -Compress";

fn ven_from_pnp(pnp: &str) -> Option<u32> {
    let i = pnp.to_ascii_uppercase().find("VEN_")?;
    u32::from_str_radix(pnp.get(i + 4..i + 8)?, 16).ok()
}

/// Pure parser for the PowerShell output, so it is tested on every OS.
pub fn parse_powershell_json(json: &str, threads: u32) -> Option<SystemInfo> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    let gpu_nodes: Vec<&Value> = match v.get("gpus") {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(o @ Value::Object(_)) => vec![o],
        _ => vec![],
    };
    let gpus = gpu_nodes
        .into_iter()
        .filter_map(|g| {
            let name = g.get("Name")?.as_str()?.to_string();
            let pnp = g.get("PNPDeviceID").and_then(|p| p.as_str()).unwrap_or("");
            Some(GpuInfo {
                vendor: GpuVendor::detect(ven_from_pnp(pnp), &name),
                // AdapterRAM is a 32-bit field: values at/over 4 GB are capped, so treat it as a lower bound.
                dedicated_vram_mb: g
                    .get("AdapterRAM")
                    .and_then(|r| r.as_u64())
                    .map(|b| b / (1024 * 1024)),
                driver_version: g
                    .get("DriverVersion")
                    .and_then(|d| d.as_str())
                    .map(String::from),
                name,
            })
        })
        .collect();
    Some(SystemInfo {
        os: v
            .get("os")
            .and_then(|x| x.as_str())
            .unwrap_or("Windows")
            .trim()
            .to_string(),
        cpu_name: v
            .get("cpu")
            .and_then(|x| x.as_str())
            .unwrap_or("Unknown CPU")
            .trim()
            .to_string(),
        cpu_threads: threads,
        ram_mb: v
            .get("ram")
            .and_then(|x| x.as_u64())
            .map(|b| b / (1024 * 1024))
            .unwrap_or(0),
        gpus,
    })
}

pub fn collect() -> SystemInfo {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", PS_SCRIPT]);
        if let Ok(o) = crate::ffmpeg::run(c, std::time::Duration::from_secs(8)) {
            if o.status_ok {
                if let Some(s) = parse_powershell_json(&String::from_utf8_lossy(&o.stdout), threads)
                {
                    return s;
                }
            }
        }
        SystemInfo {
            os: "Windows".into(),
            cpu_name: std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
            cpu_threads: threads,
            ram_mb: 0,
            gpus: vec![],
        }
    }
    #[cfg(not(windows))]
    {
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split(':').nth(1))
                    .map(|x| x.trim().to_string())
            })
            .unwrap_or_else(|| "Unknown CPU".into());
        let ram_mb = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("MemTotal"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|k| k.parse::<u64>().ok())
            })
            .map(|kb| kb / 1024)
            .unwrap_or(0);
        SystemInfo {
            os: std::env::consts::OS.into(),
            cpu_name: cpu,
            cpu_threads: threads,
            ram_mb,
            gpus: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_powershell_output() {
        let j = r#"{"cpu":"Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz","ram":17042587648,"os":"Microsoft Windows 11 Home",
            "gpus":[{"Name":"Intel(R) UHD Graphics 620","AdapterRAM":1073741824,"DriverVersion":"31.0.101.2111","PNPDeviceID":"PCI\\VEN_8086&DEV_5917&SUBSYS_..."},
                    {"Name":"NVIDIA GeForce MX150","AdapterRAM":2147483648,"DriverVersion":"31.0.15.3623","PNPDeviceID":"PCI\\VEN_10DE&DEV_1D12"}]}"#;
        let s = parse_powershell_json(j, 8).unwrap();
        assert_eq!(s.gpus.len(), 2);
        assert_eq!(s.gpus[0].vendor, GpuVendor::Intel);
        assert_eq!(s.gpus[1].vendor, GpuVendor::Nvidia);
        assert_eq!(s.ram_mb, 16253);
        assert_eq!(s.primary_gpu().unwrap().name, "NVIDIA GeForce MX150");
    }

    #[test]
    fn single_gpu_object_and_garbage() {
        let j = r#"{"cpu":"x","gpus":{"Name":"AMD Radeon(TM) Graphics","PNPDeviceID":"PCI\\VEN_1002&DEV_1"}}"#;
        assert_eq!(
            parse_powershell_json(j, 4).unwrap().gpus[0].vendor,
            GpuVendor::Amd
        );
        assert!(parse_powershell_json("not json", 4).is_none());
    }

    #[test]
    fn collect_never_panics() {
        let s = collect();
        assert!(s.cpu_threads >= 1);
    }
}
