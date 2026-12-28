//! Mensajes entre hilos de trabajo y la interfaz + monitor de dispositivos (Módulo A).

use crate::core::models::{DeviceState, LibraryScan, MediaScan};
use crate::device::{connection, detection};
use crate::sync::OpEvent;
use async_channel::Sender;
use std::time::Duration;

#[derive(Debug)]
pub enum UiMsg {
    Device(DeviceState),
    ScanProgress(usize, usize),
    Library(String, LibraryScan),
    Media(String, MediaScan),
    Tracks(String, Vec<crate::core::models::Track>),
    Op(OpEvent),
    RefreshLibrary,
    Toast(String),
}

fn publish(tx: &Sender<UiMsg>, last: &mut Option<DeviceState>, s: DeviceState) {
    if last.as_ref() != Some(&s) {
        *last = Some(s.clone());
        let _ = tx.send_blocking(UiMsg::Device(s));
    }
}

fn evaluate(tx: &Sender<UiMsg>, last: &mut Option<DeviceState>, udid: &str) -> DeviceState {
    if let Some(DeviceState::Connected(i, m)) = last {
        if i.udid == udid && m.exists() {
            return last.clone().unwrap();
        }
    }
    if !matches!(last, Some(DeviceState::PairingRequired(u)) if u == udid) {
        publish(tx, last, DeviceState::Detected(udid.to_string()));
    }
    if !detection::pairing_valid(udid) {
        return DeviceState::PairingRequired(udid.to_string());
    }
    let info = match detection::get_info(udid) {
        Ok(i) => i,
        Err(e) => return DeviceState::Error(e),
    };
    match connection::ensure_mounted(udid) {
        Ok(m) => {
            if let Ok(c) = crate::database::open_cache() {
                let _ = crate::database::repository::upsert_device(&c, &info);
            }
            DeviceState::Connected(info, m)
        }
        Err(e) => DeviceState::Error(e),
    }
}

pub fn spawn_monitor(tx: Sender<UiMsg>) {
    std::thread::spawn(move || {
        let mut last: Option<DeviceState> = None;
        loop {
            if !detection::tools_available() {
                publish(
                    &tx,
                    &mut last,
                    DeviceState::Error("No se encontró libimobiledevice (idevice_id). Instala el paquete libimobiledevice.".into()),
                );
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            let state = match detection::list_udids().first() {
                Some(u) => evaluate(&tx, &mut last, u),
                None => DeviceState::NoDevice,
            };
            publish(&tx, &mut last, state);
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}
