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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Grid,
    List,
}

pub struct MediaView {
    pub widget: gtk::Box,
    ctx: Rc<Ctx>,
    stack: gtk::Stack,
    flow: gtk::FlowBox,
    list: gtk::ListBox,
    items: Rc<RefCell<Vec<MediaItem>>>,
    visible_indices: Rc<RefCell<Vec<usize>>>,
    filter: Rc<Cell<KindFilter>>,
    mode: Rc<Cell<ViewMode>>,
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
        // ── Barra superior: filtros + buscador + selector de vista ───────────
        let all_btn = gtk::ToggleButton::builder().label("Todo").active(true).build();
        let photo_btn = gtk::ToggleButton::builder().label("Fotos").group(&all_btn).build();
        let video_btn = gtk::ToggleButton::builder().label("Videos").group(&all_btn).build();
        let kind_box = gtk::Box::builder().css_classes(["linked"]).build();
        kind_box.append(&all_btn);
        kind_box.append(&photo_btn);
        kind_box.append(&video_btn);

        let search = gtk::SearchEntry::builder()
            .placeholder_text("Buscar por nombre, fecha (2024-05) o carpeta…")
            .hexpand(true)
            .build();

        let grid_btn = gtk::ToggleButton::builder()
            .icon_name("view-grid-symbolic")
            .tooltip_text("Vista en cuadrícula")
            .active(true)
            .build();
        let list_btn = gtk::ToggleButton::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text("Vista en lista")
            .group(&grid_btn)
            .build();
        let view_box = gtk::Box::builder().css_classes(["linked"]).build();
        view_box.append(&grid_btn);
        view_box.append(&list_btn);

        let top = gtk::Box::builder()
            .spacing(12)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(14)
            .margin_end(14)
            .build();
        top.append(&kind_box);
        top.append(&search);
        top.append(&view_box);

        // ── Contenido: cuadrícula (FlowBox) y lista (ListBox) ────────────────
        let flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::Multiple)
            .homogeneous(true)
            .max_children_per_line(6)
            .min_children_per_line(2)
            .row_spacing(16)
            .column_spacing(16)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .valign(gtk::Align::Start)
            .build();

        let grid_scroll = gtk::ScrolledWindow::builder()
            .child(&flow)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Multiple)
            .css_classes(["boxed-list"])
            .margin_top(14)
            .margin_bottom(14)
            .margin_start(16)
            .margin_end(16)
            .valign(gtk::Align::Start)
            .build();

        let list_scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();

        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .vexpand(true)
            .build();
        stack.add_named(&grid_scroll, Some("grid"));
        stack.add_named(&list_scroll, Some("list"));
        stack.set_visible_child_name("grid");

        // ── Barra inferior de acciones y estado ──────────────────────────────
        let status = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        let sel_status = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["caption-heading"])
            .build();
        let info_col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        info_col.append(&sel_status);
        info_col.append(&status);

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

        let bottom = gtk::Box::builder()
            .spacing(12)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(14)
            .margin_end(14)
            .build();
        bottom.append(&info_col);
        bottom.append(&organize);
        bottom.append(&select_all_btn);
        bottom.append(&export_btn);

        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&top);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&stack);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&bottom);

        let this = Rc::new(Self {
            widget,
            ctx,
            stack,
            flow: flow.clone(),
            list: list.clone(),
            items: Rc::new(RefCell::new(Vec::new())),
            visible_indices: Rc::new(RefCell::new(Vec::new())),
            filter: Rc::new(Cell::new(KindFilter::All)),
            mode: Rc::new(Cell::new(ViewMode::Grid)),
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

        for (btn, m) in [(grid_btn, ViewMode::Grid), (list_btn, ViewMode::List)] {
            let t = this.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() && t.mode.get() != m {
                    t.mode.set(m);
                    t.stack.set_visible_child_name(if m == ViewMode::Grid { "grid" } else { "list" });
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
            list.connect_selected_rows_changed(move |_| t.update_selection_info());
        }

        {
            let t = this.clone();
            select_all_btn.connect_clicked(move |_| {
                let visible_count = t.visible_indices.borrow().len();
                match t.mode.get() {
                    ViewMode::Grid => {
                        if t.flow.selected_children().len() == visible_count && visible_count > 0 {
                            t.flow.unselect_all();
                        } else {
                            t.flow.select_all();
                        }
                    }
                    ViewMode::List => {
                        if t.list.selected_rows().len() == visible_count && visible_count > 0 {
                            t.list.unselect_all();
                        } else {
                            t.list.select_all();
                        }
                    }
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
        match self.mode.get() {
            ViewMode::Grid => self
                .flow
                .selected_children()
                .into_iter()
                .filter_map(|c| vis.get(c.index() as usize).and_then(|&i| all.get(i)).cloned())
                .collect(),
            ViewMode::List => self
                .list
                .selected_rows()
                .into_iter()
                .filter_map(|r| vis.get(r.index() as usize).and_then(|&i| all.get(i)).cloned())
                .collect(),
        }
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
            self.sel_status.set_text("Ningún elemento seleccionado (clic o Ctrl+clic para seleccionar)");
        } else {
            let bytes: u64 = sel.iter().map(|i| i.size).sum();
            self.sel_status.set_text(&format!(
                "{} {} · {}",
                sel.len(),
                if sel.len() == 1 { "seleccionado" } else { "seleccionados" },
                format_bytes(bytes)
            ));
        }
    }

    fn build_thumb_box(item: &MediaItem, w: i32, h: i32, show_badge: bool) -> (gtk::Overlay, gtk::Picture) {
        let pic = gtk::Picture::builder()
            .width_request(w)
            .height_request(h)
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .build();
        let placeholder_icon = if item.kind == MediaKind::Video {
            "video-x-generic-symbolic"
        } else {
            "image-x-generic-symbolic"
        };
        let bg = gtk::Box::builder()
            .width_request(w)
            .height_request(h)
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Fill)
            .css_classes(["media-thumb-bg"])
            .build();
        let icon = gtk::Image::builder()
            .icon_name(placeholder_icon)
            .pixel_size(if w > 100 { 36 } else { 22 })
            .hexpand(true)
            .vexpand(true)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["dim-label"])
            .build();
        bg.append(&icon);

        let overlay = gtk::Overlay::builder()
            .width_request(w)
            .height_request(h)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["media-thumb"])
            .build();
        overlay.set_child(Some(&bg));
        overlay.add_overlay(&pic);

        if show_badge && item.kind == MediaKind::Video {
            let badge = gtk::Label::builder()
                .label(format!("▶ {}", item.ext))
                .halign(gtk::Align::End)
                .valign(gtk::Align::End)
                .margin_bottom(6)
                .margin_end(6)
                .css_classes(["media-badge"])
                .build();
            overlay.add_overlay(&badge);
        }

        (overlay, pic)
    }

    fn rebuild(self: &Rc<Self>) {
        while let Some(c) = self.flow.first_child() {
            self.flow.remove(&c);
        }
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let gen = self.generation.get().wrapping_add(1);
        self.generation.set(gen);

        let all = self.items.borrow();
        let filter = self.filter.get();
        let mode = self.mode.get();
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
            let pos = vis.len() - 1;

            match mode {
                ViewMode::Grid => {
                    let (thumb, pic) = Self::build_thumb_box(item, 180, 135, true);

                    let title = gtk::Label::builder()
                        .label(&item.file_name)
                        .xalign(0.0)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(["caption-heading"])
                        .build();
                    let sub = gtk::Label::builder()
                        .label(format!("{} · {}", item.date_text(), format_bytes(item.size)))
                        .xalign(0.0)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(["caption", "dim-label"])
                        .build();

                    let footer = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .spacing(2)
                        .margin_top(8)
                        .margin_bottom(8)
                        .margin_start(10)
                        .margin_end(10)
                        .build();
                    footer.append(&title);
                    footer.append(&sub);

                    let card = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .spacing(0)
                        .overflow(gtk::Overflow::Hidden)
                        .css_classes(["card", "media-card"])
                        .build();
                    card.append(&thumb);
                    card.append(&footer);

                    self.flow.append(&card);
                    pics.push((pos, item.clone(), pic));
                }
                ViewMode::List => {
                    let (thumb, pic) = Self::build_thumb_box(item, 72, 54, false);
                    let title = gtk::Label::builder()
                        .label(&item.file_name)
                        .xalign(0.0)
                        .hexpand(true)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(["heading"])
                        .build();
                    let kind_text = if item.kind == MediaKind::Video {
                        format!("Video ({})", item.ext)
                    } else {
                        format!("Foto ({})", item.ext)
                    };
                    let meta = gtk::Label::builder()
                        .label(format!("{kind_text} · Carpeta {}", item.folder))
                        .xalign(0.0)
                        .css_classes(["caption", "dim-label"])
                        .build();
                    let mid = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .spacing(3)
                        .valign(gtk::Align::Center)
                        .hexpand(true)
                        .build();
                    mid.append(&title);
                    mid.append(&meta);

                    let date = gtk::Label::builder()
                        .label(item.date_text())
                        .xalign(1.0)
                        .css_classes(["dim-label"])
                        .build();
                    let size = gtk::Label::builder()
                        .label(format_bytes(item.size))
                        .xalign(1.0)
                        .css_classes(["caption", "dim-label"])
                        .build();
                    let right = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .spacing(2)
                        .valign(gtk::Align::Center)
                        .build();
                    right.append(&date);
                    right.append(&size);

                    let row = gtk::Box::builder()
                        .orientation(gtk::Orientation::Horizontal)
                        .spacing(12)
                        .margin_top(6)
                        .margin_bottom(6)
                        .margin_start(10)
                        .margin_end(12)
                        .build();
                    row.append(&thumb);
                    row.append(&mid);
                    row.append(&right);

                    self.list.append(&row);
                    pics.push((pos, item.clone(), pic));
                }
            }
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
