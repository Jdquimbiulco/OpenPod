//! Detección de dispositivos Apple mediante las herramientas de libimobiledevice
//! (invocadas como procesos controlados, sin shell y con argumentos fijos).

use crate::core::models::DeviceInfo;
use std::collections::HashMap;
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> Option<(bool, String, String)> {
    let out = Command::new(cmd).args(args).output().ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// UDIDs de los dispositivos conectados por USB.
pub fn list_udids() -> Vec<String> {
    match run("idevice_id", &["-l"]) {
        Some((true, out, _)) => out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("ERROR"))
            .map(String::from)
            .collect(),
        _ => vec![],
    }
}

pub fn tools_available() -> bool {
    Command::new("idevice_id").arg("-h").output().is_ok()
}

pub fn pairing_valid(udid: &str) -> bool {
    matches!(run("idevicepair", &["-u", udid, "validate"]), Some((true, _, _)))
}

pub fn request_pairing(udid: &str) -> Result<String, String> {
    match run("idevicepair", &["-u", udid, "pair"]) {
        Some((true, o, _)) => Ok(o.trim().to_string()),
        Some((false, o, e)) => Err(format!("{}{}", o.trim(), e.trim())),
        None => Err("No se pudo ejecutar idevicepair (¿libimobiledevice instalado?)".into()),
    }
}

pub fn parse_key_values(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

pub fn get_info(udid: &str) -> Result<DeviceInfo, String> {
    let (ok, out, err) = run("ideviceinfo", &["-u", udid])
        .ok_or("No se pudo ejecutar ideviceinfo (¿libimobiledevice instalado?)")?;
    if !ok {
        return Err(format!("ideviceinfo falló: {}", err.trim()));
    }
    let m = parse_key_values(&out);
    let get = |k: &str| m.get(k).cloned().unwrap_or_default();
    let mut info = DeviceInfo {
        udid: udid.to_string(),
        name: get("DeviceName"),
        product_type: get("ProductType"),
        model_number: get("ModelNumber"),
        hardware_model: get("HardwareModel"),
        ios_version: get("ProductVersion"),
        ..Default::default()
    };
    if let Some((true, o, _)) = run("ideviceinfo", &["-u", udid, "-q", "com.apple.disk_usage"]) {
        let d = parse_key_values(&o);
        let num = |k: &str| d.get(k).and_then(|v| v.parse::<u64>().ok());
        info.total_bytes = num("TotalDataCapacity")
            .or_else(|| num("TotalDiskCapacity"))
            .unwrap_or(0);
        info.free_bytes = num("TotalDataAvailable")
            .or_else(|| num("AmountDataAvailable"))
            .unwrap_or(0);
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ideviceinfo_output() {
        let m = parse_key_values("DeviceName: iPod de Juan\nProductVersion: 9.3.5\nWiFiAddress: aa:bb:cc\n");
        assert_eq!(m["DeviceName"], "iPod de Juan");
        assert_eq!(m["ProductVersion"], "9.3.5");
        assert_eq!(m["WiFiAddress"], "aa:bb:cc");
    }
}
