use crate::core::models::{format_bytes, DeviceInfo, LibraryScan, TrackSource};
use adw::prelude::*;

pub struct DeviceView {
    pub widget: adw::PreferencesPage,
    name: adw::ActionRow,
    model: adw::ActionRow,
    hardware: adw::ActionRow,
    ios: adw::ActionRow,
    udid: adw::ActionRow,
    storage_text: adw::ActionRow,
    level: gtk::LevelBar,
    songs: adw::ActionRow,
    source: adw::ActionRow,
    orphans: adw::ActionRow,
    missing: adw::ActionRow,
    dups: adw::ActionRow,
    pub refresh_btn: gtk::Button,
}

fn row(title: &str, subtitle: &str) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(title).subtitle(subtitle).subtitle_selectable(true).build();
    r.add_css_class("property");
    r
}

impl DeviceView {
    pub fn new() -> Self {
        let page = adw::PreferencesPage::new();

        let g1 = adw::PreferencesGroup::builder().title("Dispositivo").build();
        let (name, model, hardware, ios, udid) =
            (row("Nombre", "—"), row("Modelo", "—"), row("Hardware", "—"), row("Versión de iOS", "—"), row("UDID", "—"));
        for r in [&name, &model, &hardware, &ios, &udid] {
            g1.add(r);
        }
        page.add(&g1);

        let g2 = adw::PreferencesGroup::builder().title("Almacenamiento").build();
        let storage_text = row("Espacio", "—");
        let level = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).value(0.0).margin_top(6).margin_bottom(10).margin_start(12).margin_end(12).build();
        g2.add(&storage_text);
        let lr = adw::PreferencesRow::new();
        lr.set_child(Some(&level));
        g2.add(&lr);
        page.add(&g2);

        let g3 = adw::PreferencesGroup::builder().title("Biblioteca").build();
        let refresh_btn = gtk::Button::builder().label("Actualizar").valign(gtk::Align::Center).build();
        g3.set_header_suffix(Some(&refresh_btn));
        let (songs, source, orphans, missing, dups) = (
            row("Canciones", "—"),
            row("Fuente de datos", "—"),
            row("Archivos huérfanos", "—"),
            row("Entradas sin archivo", "—"),
            row("Canciones duplicadas", "—"),
        );
        for r in [&songs, &source, &orphans, &missing, &dups] {
            g3.add(r);
        }
        page.add(&g3);

        let g4 = adw::PreferencesGroup::builder()
            .title("Capacidades verificadas")
            .description("OpenPod nunca presenta como funcional lo que el protocolo no permite.")
            .build();
        g4.add(&row("Leer biblioteca (MediaLibrary.sqlitedb, solo lectura)", "Disponible"));
        g4.add(&row("Exportar canciones al PC (SHA-256 verificado)", "Disponible"));
        g4.add(&row("Añadir música al iPod (protocolo ATC / Delta Sync)", "Disponible (conserva la biblioteca existente)"));
        page.add(&g4);

        Self { widget: page, name, model, hardware, ios, udid, storage_text, level, songs, source, orphans, missing, dups, refresh_btn }
    }

    pub fn set_info(&self, i: &DeviceInfo) {
        self.name.set_subtitle(&i.name);
        self.model.set_subtitle(&i.friendly_model());
        self.hardware.set_subtitle(&i.hardware_model);
        self.ios.set_subtitle(&i.ios_version);
        self.udid.set_subtitle(&i.udid);
        if i.total_bytes > 0 {
            self.storage_text.set_subtitle(&format!(
                "{} usados · {} disponibles de {}",
                format_bytes(i.used_bytes()),
                format_bytes(i.free_bytes),
                format_bytes(i.total_bytes)
            ));
            self.level.set_value(i.used_bytes() as f64 / i.total_bytes as f64);
        } else {
            self.storage_text.set_subtitle("No disponible");
        }
    }

    pub fn set_library(&self, s: Option<&LibraryScan>) {
        match s {
            None => {
                for r in [&self.songs, &self.source, &self.orphans, &self.missing, &self.dups] {
                    r.set_subtitle("—");
                }
            }
            Some(s) => {
                self.songs.set_subtitle(&s.tracks.len().to_string());
                self.source.set_subtitle(match s.source {
                    TrackSource::MediaLibrary => "MediaLibrary.sqlitedb (copia de solo lectura)".to_string(),
                    TrackSource::FileScan => format!("Escaneo de archivos y etiquetas. {}", s.note.clone().unwrap_or_default()),
                }.as_str());
                let (o, m) = if s.source == TrackSource::MediaLibrary {
                    (s.orphans.len().to_string(), s.missing.len().to_string())
                } else {
                    ("n/d".into(), "n/d".into())
                };
                self.orphans.set_subtitle(&o);
                self.missing.set_subtitle(&m);
                self.dups.set_subtitle(&s.tracks.iter().filter(|t| t.duplicate).count().to_string());
            }
        }
    }
}
