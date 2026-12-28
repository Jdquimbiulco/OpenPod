pub mod device_view;
pub mod library_view;
pub mod media_view;
pub mod sidebar;
pub mod transfers_view;
pub mod window;

use crate::app::UiMsg;
use crate::core::models::{MediaItem, Track};
use crate::sync::atc::sync_tracks_to_ipod;
use crate::sync::transfer::export_tracks;
use crate::sync::validation::LocalTrack;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Estado compartido de la interfaz.
pub struct Ctx {
    pub tx: async_channel::Sender<UiMsg>,
    pub window: gtk::Window,
    pub mount: RefCell<Option<PathBuf>>,
    pub udid: RefCell<String>,
    pub tracks: RefCell<Vec<Track>>,
    pub next_op: Cell<u64>,
    pub cancel: RefCell<Arc<AtomicBool>>,
}

impl Ctx {
    pub fn toast(&self, s: impl Into<String>) {
        let _ = self.tx.send_blocking(UiMsg::Toast(s.into()));
    }

    pub fn cancel_current(&self) {
        self.cancel.borrow().store(true, Ordering::SeqCst);
    }

    /// Transfiere canciones locales del PC al iPod mediante el protocolo oficial ATC (Delta Sync).
    pub fn transfer_to_ipod(self: &Rc<Self>, tracks: Vec<LocalTrack>) {
        if tracks.is_empty() {
            return;
        }
        let udid = self.udid.borrow().clone();
        if udid.is_empty() {
            self.toast("Conecta tu iPod antes de transferir.");
            return;
        }
        let id = self.next_op.get() + 1;
        self.next_op.set(id);
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel.borrow_mut() = cancel.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let synced_ok = AtomicBool::new(false);
            sync_tracks_to_ipod(id, udid, tracks, cancel, |ev| {
                if let crate::sync::OpEvent::Finished { ok, .. } = &ev {
                    if *ok > 0 {
                        synced_ok.store(true, Ordering::SeqCst);
                    }
                }
                let _ = tx.send_blocking(UiMsg::Op(ev));
            });
            if synced_ok.load(Ordering::SeqCst) {
                let _ = tx.send_blocking(UiMsg::RefreshLibrary);
            }
        });
    }

    /// Exporta fotos y videos del iPod a una carpeta del PC (solo lectura en el dispositivo).
    pub fn export_media(self: &Rc<Self>, items: Vec<MediaItem>, organize_by_date: bool) {
        if items.is_empty() {
            return;
        }
        let Some(root) = self.mount.borrow().clone() else { return };
        let udid = self.udid.borrow().clone();
        let dialog = gtk::FileDialog::builder()
            .title("Carpeta de destino para Fotos y Videos")
            .build();
        let this = self.clone();
        dialog.select_folder(Some(&self.window), None::<&gtk::gio::Cancellable>, move |res| {
            let Ok(file) = res else { return };
            let Some(dest) = file.path() else { return };
            let id = this.next_op.get() + 1;
            this.next_op.set(id);
            let cancel = Arc::new(AtomicBool::new(false));
            *this.cancel.borrow_mut() = cancel.clone();
            this.toast(format!("Exportando {} elementos (ver progreso en Transferencias)…", items.len()));
            let tx = this.tx.clone();
            std::thread::spawn(move || {
                crate::media::export_media(id, root, udid, items, dest, organize_by_date, cancel, |ev| {
                    let _ = tx.send_blocking(UiMsg::Op(ev));
                });
            });
        });
    }

    /// Exporta pistas del iPod a una carpeta del PC (solo lectura en el dispositivo).
    pub fn export(self: &Rc<Self>, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        let Some(root) = self.mount.borrow().clone() else { return };
        let udid = self.udid.borrow().clone();
        let dialog = gtk::FileDialog::builder().title("Carpeta de destino en el PC").build();
        let this = self.clone();
        dialog.select_folder(Some(&self.window), None::<&gtk::gio::Cancellable>, move |res| {
            let Ok(file) = res else { return };
            let Some(dest) = file.path() else { return };
            let id = this.next_op.get() + 1;
            this.next_op.set(id);
            let cancel = Arc::new(AtomicBool::new(false));
            *this.cancel.borrow_mut() = cancel.clone();
            this.toast(format!("Exportando {} canciones (ver progreso en Transferencias)…", tracks.len()));
            let tx = this.tx.clone();
            std::thread::spawn(move || {
                export_tracks(id, root, udid, tracks, dest, cancel, |ev| {
                    let _ = tx.send_blocking(UiMsg::Op(ev));
                });
            });
        });
    }
}
