use gtk::prelude::*;

pub const PAGES: &[(&str, &str, &str)] = &[
    ("biblioteca", "Biblioteca", "folder-music-symbolic"),
    ("artistas", "Artistas", "system-users-symbolic"),
    ("albumes", "Álbumes", "media-optical-symbolic"),
    ("canciones", "Canciones", "audio-x-generic-symbolic"),
    ("media", "Fotos y Videos", "camera-photo-symbolic"),
    ("transferencias", "Transferencias", "document-send-symbolic"),
    ("dispositivo", "Dispositivo", "multimedia-player-symbolic"),
];

pub fn build() -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["navigation-sidebar"])
        .build();
    for (id, label, icon) in PAGES {
        let row = gtk::ListBoxRow::new();
        row.set_widget_name(id);
        let b = gtk::Box::builder().spacing(12).margin_top(8).margin_bottom(8).margin_start(6).margin_end(6).build();
        b.append(&gtk::Image::from_icon_name(icon));
        b.append(&gtk::Label::builder().label(*label).xalign(0.0).build());
        row.set_child(Some(&b));
        list.append(&row);
    }
    list
}

pub fn select(list: &gtk::ListBox, id: &str) {
    for (i, (pid, _, _)) in PAGES.iter().enumerate() {
        if *pid == id {
            if let Some(r) = list.row_at_index(i as i32) {
                list.select_row(Some(&r));
            }
        }
    }
}
