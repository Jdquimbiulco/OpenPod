use super::Ctx;
use crate::core::models::{format_bytes, MediaItem, MediaKind, MediaScan};
use crate::media::ensure_thumbnail;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum KindFilter {
    All,
    Photos,
    Videos,
}

pub struct MediaView {
    pub widget: gtk::Box,
    ctx: Rc<Ctx>,
    flow: gtk::FlowBox,
    items: Rc<RefCell<Vec<MediaItem>>>,
    visible_indices: Rc<RefCell<Vec<usize>>>,
    filter: Rc<Cell<KindFilter>>,
    query: Rc<RefCell<String>>,
    organize: gtk::CheckButton,
    export_btn: gtk::Button,
    select_all_btn: gtk::Button,
    status: gtk::Label,
    sel_status: gtk::Label,
    ignored_sidecars: Cell<usize>,
    generation: Rc<Cell<u64>>,
}

impl MediaView {
    pub fn new(ctx: Rc<Ctx>) -> Rc<Self> {
        let all_btn = gtk::ToggleButton::builder().label("Todo").active(true).build();
        let photo_btn = gtk::ToggleButton::builder().label("Fotos").group(&all_btn).build();
        let video_btn = gtk::ToggleButton::builder().label("Videos").group(&all_btn).build();
        let linked = gtk::Box::builder().css_classes(["linked"]).build();
        linked.append(&all_btn);
        linked.append(&photo_btn);
        linked.append(&video_btn);

        let search = gtk::SearchEntry::builder()
            .placeholder_text("Buscar por nombre, fecha (2024-05) o carpeta…")
            .hexpand(true)
            .build();
        let organize = gtk::CheckButton::builder()
            .label("Organizar por fecha")
            .active(true)
            .tooltip_text("Agrupa lo exportado en carpetas Fotos/AAAA-MM y Videos/AAAA-MM")
            .build();
        let select_all_btn = gtk::Button::with_label("Seleccionar todo");
        let export_btn = gtk::Button::builder()
            .label("Exportar al PC…")
            .css_classes(["suggested-action"])
            .sensitive(false)
            .tooltip_text("Copia las fotos y videos seleccionados a una carpeta del PC (verificado con SHA-256)")
            .build();

        let top = gtk::Box::builder()
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        top.append(&linked);
        top.append(&search);
        top.append(&organize);
        top.append(&select_all_btn);
        top.append(&export_btn);

        let flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::Multiple)
            .homogeneous(true)
            .max_children_per_line(8)
            .min_children_per_line(2)
            .row_spacing(10)
            .column_spacing(10)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(10)
            .margin_end(10)
            .valign(gtk::Align::Start)
            .build();

        let scroller = gtk::ScrolledWindow::builder().child(&flow).vexpand(true).build();

        let status = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["dim-label"]).build();
        let sel_status = gtk::Label::builder().xalign(1.0).css_classes(["dim-label"]).build();
        let bottom = gtk::Box::builder()
            .spacing(12)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(10)
            .margin_end(10)
            .build();
        bottom.append(&status);
        bottom.append(&sel_status);

        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&top);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&scroller);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&bottom);

        let this = Rc::new(Self {
            widget,
            ctx,
            flow: flow.clone(),
            items: Rc::new(RefCell::new(Vec::new())),
            visible_indices: Rc::new(RefCell::new(Vec::new())),
            filter: Rc::new(Cell::new(KindFilter::All)),
            query: Rc::new(RefCell::new(String::new())),
            organize,
            export_btn: export_btn.clone(),
            select_all_btn: select_all_btn.clone(),
            status,
            sel_status,
            ignored_sidecars: Cell::new(0),
            generation: Rc::new(Cell::new(0)),
        });

        for (btn, kind) in [
            (all_btn, KindFilter::All),
            (photo_btn, KindFilter::Photos),
            (video_btn, KindFilter::Videos),
        ] {
            let t = this.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() {
                    t.filter.set(kind);
                    t.rebuild();
                }
            });
        }

        {
            let t = this.clone();
            search.connect_search_changed(move |s| {
                *t.query.borrow_mut() = s.text().to_lowercase();
                t.rebuild();
            });
        }

        {
            let t = this.clone();
            flow.connect_selected_children_changed(move |_| t.update_selection_info());
        }

        {
            let t = this.clone();
            select_all_btn.connect_clicked(move |_| {
                let selected_count = t.flow.selected_children().len();
                let visible_count = t.visible_indices.borrow().len();
                if selected_count == visible_count && visible_count > 0 {
                    t.flow.unselect_all();
                } else {
                    t.flow.select_all();
                }
            });
        }

        {
            let t = this.clone();
            export_btn.connect_clicked(move |_| {
                let chosen = t.selected_items();
                if !chosen.is_empty() {
                    t.ctx.export_media(chosen, t.organize.is_active());
                }
            });
        }

        this
    }

    pub fn set_scan(self: &Rc<Self>, scan: Option<MediaScan>) {
        match scan {
            None => {
                self.items.borrow_mut().clear();
                self.ignored_sidecars.set(0);
            }
            Some(s) => {
                *self.items.borrow_mut() = s.items;
                self.ignored_sidecars.set(s.ignored_sidecars);
            }
        }
        self.rebuild();
    }

    fn selected_items(&self) -> Vec<MediaItem> {
        let all = self.items.borrow();
        let vis = self.visible_indices.borrow();
        self.flow
            .selected_children()
            .into_iter()
            .filter_map(|c| {
                let pos = c.index() as usize;
                vis.get(pos).and_then(|&idx| all.get(idx)).cloned()
            })
            .collect()
    }

    fn update_selection_info(&self) {
        let sel = self.selected_items();
        let visible_count = self.visible_indices.borrow().len();
        self.export_btn.set_sensitive(!sel.is_empty());
        self.select_all_btn.set_label(if !sel.is_empty() && sel.len() == visible_count {
            "Quitar selección"
        } else {
            "Seleccionar todo"
        });
        if sel.is_empty() {
            self.sel_status.set_text("Haz clic o Ctrl+clic para seleccionar");
        } else {
            let bytes: u64 = sel.iter().map(|i| i.size).sum();
            self.sel_status.set_text(&format!(
                "{} seleccionados · {}",
                sel.len(),
                format_bytes(bytes)
            ));
        }
    }

    fn rebuild(self: &Rc<Self>) {
        while let Some(c) = self.flow.first_child() {
            self.flow.remove(&c);
        }
        let gen = self.generation.get().wrapping_add(1);
        self.generation.set(gen);

        let all = self.items.borrow();
        let filter = self.filter.get();
        let q = self.query.borrow().clone();

        let mut vis = Vec::new();
        let mut pics: Vec<(usize, MediaItem, gtk::Picture)> = Vec::new();

        for (idx, item) in all.iter().enumerate() {
            match filter {
                KindFilter::Photos if item.kind != MediaKind::Photo => continue,
                KindFilter::Videos if item.kind != MediaKind::Video => continue,
                _ => {}
            }
            if !q.is_empty()
                && !item.file_name.to_lowercase().contains(&q)
                && !item.date_text().contains(&q)
                && !item.folder.to_lowercase().contains(&q)
                && !item.ext.to_lowercase().contains(&q)
            {
                continue;
            }
            vis.push(idx);

            let pic = gtk::Picture::builder()
                .width_request(160)
                .height_request(120)
                .content_fit(gtk::ContentFit::Cover)
                .build();
            let placeholder_icon = if item.kind == MediaKind::Video {
                "video-x-generic-symbolic"
            } else {
                "image-x-generic-symbolic"
            };
            let fallback = gtk::Image::builder()
                .icon_name(placeholder_icon)
                .pixel_size(40)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .build();

            let overlay = gtk::Overlay::new();
            overlay.set_child(Some(&fallback));
            overlay.add_overlay(&pic);

            if item.kind == MediaKind::Video {
                let badge = gtk::Label::builder()
                    .label(format!("▶ {}", item.ext))
                    .halign(gtk::Align::End)
                    .valign(gtk::Align::Start)
                    .margin_top(6)
                    .margin_end(6)
                    .css_classes(["osd", "caption-heading"])
                    .build();
                overlay.add_overlay(&badge);
            }

            let title = gtk::Label::builder()
                .label(&item.file_name)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["caption-heading"])
                .build();
            let sub = gtk::Label::builder()
                .label(format!("{} · {}", item.date_text(), format_bytes(item.size)))
                .xalign(0.0)
                .css_classes(["caption", "dim-label"])
                .build();

            let card = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(6)
                .margin_end(6)
                .css_classes(["card"])
                .build();
            card.append(&overlay);
            card.append(&title);
            card.append(&sub);

            self.flow.append(&card);
            pics.push((vis.len() - 1, item.clone(), pic));
        }

        let total_photos = all.iter().filter(|i| i.kind == MediaKind::Photo).count();
        let total_videos = all.iter().filter(|i| i.kind == MediaKind::Video).count();
        let ignored = self.ignored_sidecars.get();
        let sidecar_note = if ignored > 0 {
            format!(" · {ignored} auxiliares (.AAE) ocultados")
        } else {
            String::new()
        };
        self.status.set_text(&format!(
            "Mostrando {} de {} ({total_photos} fotos, {total_videos} videos){sidecar_note}",
            vis.len(),
            all.len()
        ));
        *self.visible_indices.borrow_mut() = vis;
        self.update_selection_info();

        // Carga asíncrona y ordenada de miniaturas (1 hilo dedicado para no saturar USB/AFC)
        if let Some(root) = self.ctx.mount.borrow().clone() {
            let udid = self.ctx.udid.borrow().clone();
            let jobs: Vec<(usize, MediaItem)> = pics.iter().map(|(pos, item, _)| (*pos, item.clone())).collect();
            let pic_widgets: Vec<gtk::Picture> = pics.into_iter().map(|(_, _, p)| p).collect();
            let (tx, rx) = async_channel::bounded::<(usize, std::path::PathBuf)>(16);
            let generation = self.generation.clone();

            std::thread::spawn(move || {
                for (pos, item) in jobs {
                    if let Some(thumb) = ensure_thumbnail(&root, &udid, &item) {
                        if tx.send_blocking((pos, thumb)).is_err() {
                            break;
                        }
                    }
                }
            });

            glib::spawn_future_local(async move {
                while let Ok((pos, thumb_path)) = rx.recv().await {
                    if generation.get() != gen {
                        break;
                    }
                    if let Some(pic) = pic_widgets.get(pos) {
                        if let Ok(tex) = gdk::Texture::from_filename(&thumb_path) {
                            pic.set_paintable(Some(&tex));
                        }
                    }
                }
            });
        }
    }
}
