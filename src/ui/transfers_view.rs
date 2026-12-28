use super::Ctx;
use crate::core::models::format_bytes;
use crate::sync::validation::{scan_local, LocalStatus, LocalTrack};
use crate::sync::OpEvent;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

struct OpState {
    id: u64,
    bars: Vec<gtk::ProgressBar>,
    labels: Vec<gtk::Label>,
    names: Vec<String>,
    started: Instant,
    total_bytes: u64,
}

pub struct TransfersView {
    pub widget: gtk::Box,
    ctx: Rc<Ctx>,
    local: Rc<RefCell<Vec<LocalTrack>>>,
    preview: gtk::ListBox,
    summary: gtk::Label,
    transfer_btn: gtk::Button,
    ops: gtk::ListBox,
    total_bar: gtk::ProgressBar,
    total_label: gtk::Label,
    cancel_btn: gtk::Button,
    state: RefCell<Option<OpState>>,
}

impl TransfersView {
    pub fn new(ctx: Rc<Ctx>) -> Rc<Self> {
        let menu_btn = gtk::MenuButton::builder().label("Añadir música").build();
        let files_btn = gtk::Button::builder().label("Archivos…").css_classes(["flat"]).build();
        let dir_btn = gtk::Button::builder().label("Carpeta…").css_classes(["flat"]).build();
        let pb = gtk::Box::new(gtk::Orientation::Vertical, 2);
        pb.append(&files_btn);
        pb.append(&dir_btn);
        let pop = gtk::Popover::new();
        pop.set_child(Some(&pb));
        menu_btn.set_popover(Some(&pop));
        let clear_btn = gtk::Button::with_label("Limpiar");
        let transfer_btn = gtk::Button::builder()
            .label("Transferir al iPod")
            .css_classes(["suggested-action"])
            .sensitive(false)
            .tooltip_text("Transfiere las canciones válidas (no duplicadas) al iPod usando el protocolo oficial ATC (Delta Sync)")
            .build();
        let summary = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["dim-label"]).label("Arrastra aquí archivos o carpetas, o usa «Añadir música».").build();
        let bar = gtk::Box::builder().spacing(8).margin_top(8).margin_bottom(8).margin_start(12).margin_end(12).build();
        bar.append(&menu_btn);
        bar.append(&summary);
        bar.append(&clear_btn);
        bar.append(&transfer_btn);

        let preview = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let prev_scroll = gtk::ScrolledWindow::builder().child(&preview).min_content_height(160).vexpand(true).margin_start(12).margin_end(12).build();

        let ops_title = gtk::Label::builder().label("Operaciones").xalign(0.0).css_classes(["heading"]).margin_start(12).margin_top(8).build();
        let total_bar = gtk::ProgressBar::new();
        let total_label = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["dim-label"]).label("Sin operaciones en curso. Usa «Exportar al PC…» en la biblioteca.").build();
        let cancel_btn = gtk::Button::with_label("Cancelar");
        cancel_btn.set_visible(false);
        let tot = gtk::Box::builder().spacing(8).margin_start(12).margin_end(12).build();
        let tv = gtk::Box::new(gtk::Orientation::Vertical, 4);
        tv.append(&total_bar);
        tv.append(&total_label);
        tv.set_hexpand(true);
        tot.append(&tv);
        tot.append(&cancel_btn);
        let ops = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let ops_scroll = gtk::ScrolledWindow::builder().child(&ops).min_content_height(160).vexpand(true).margin_start(12).margin_end(12).margin_bottom(12).build();

        let widget = gtk::Box::new(gtk::Orientation::Vertical, 6);
        widget.append(&bar);
        widget.append(&prev_scroll);
        widget.append(&ops_title);
        widget.append(&tot);
        widget.append(&ops_scroll);

        let this = Rc::new(Self {
            widget, ctx: ctx.clone(), local: Rc::new(RefCell::new(vec![])), preview, summary, transfer_btn: transfer_btn.clone(),
            ops, total_bar, total_label, cancel_btn: cancel_btn.clone(), state: RefCell::new(None),
        });

        {
            let (t, pop) = (this.clone(), pop.clone());
            files_btn.connect_clicked(move |_| {
                pop.popdown();
                let t2 = t.clone();
                gtk::FileDialog::new().open_multiple(Some(&t.ctx.window), None::<&gio::Cancellable>, move |res| {
                    if let Ok(m) = res {
                        let paths: Vec<PathBuf> = (0..m.n_items()).filter_map(|i| m.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).collect();
                        t2.add_paths(paths);
                    }
                });
            });
        }
        {
            let (t, pop) = (this.clone(), pop);
            dir_btn.connect_clicked(move |_| {
                pop.popdown();
                let t2 = t.clone();
                gtk::FileDialog::new().select_folder(Some(&t.ctx.window), None::<&gio::Cancellable>, move |res| {
                    if let Some(p) = res.ok().and_then(|f| f.path()) {
                        t2.add_paths(vec![p]);
                    }
                });
            });
        }
        {
            let t = this.clone();
            clear_btn.connect_clicked(move |_| {
                t.local.borrow_mut().clear();
                t.render_preview();
            });
        }
        {
            let t = this.clone();
            transfer_btn.connect_clicked(move |_| {
                let ready: Vec<LocalTrack> = t
                    .local
                    .borrow()
                    .iter()
                    .filter(|l| l.status == LocalStatus::Ready)
                    .cloned()
                    .collect();
                if ready.is_empty() {
                    return;
                }
                t.ctx.transfer_to_ipod(ready);
            });
        }
        {
            let ctx = ctx;
            cancel_btn.connect_clicked(move |_| ctx.cancel_current());
        }
        this
    }

    pub fn add_paths(self: &Rc<Self>, paths: Vec<PathBuf>) {
        self.summary.set_text("Analizando archivos…");
        let device = self.ctx.tracks.borrow().clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(scan_local(&paths, &device));
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(found) = rx.recv().await {
                let mut cur = this.local.borrow_mut();
                for f in found {
                    if !cur.iter().any(|c| c.path == f.path) {
                        cur.push(f);
                    }
                }
                drop(cur);
                this.render_preview();
            }
        });
    }

    fn render_preview(&self) {
        while let Some(c) = self.preview.first_child() {
            self.preview.remove(&c);
        }
        let local = self.local.borrow();
        let (mut ready, mut dup, mut bad, mut bytes) = (0, 0, 0, 0u64);
        for l in local.iter() {
            let (status, class) = match &l.status {
                LocalStatus::Ready => { ready += 1; bytes += l.track.size; ("Lista".to_string(), "success") }
                LocalStatus::Duplicate => { dup += 1; ("Duplicada (ya está en el iPod o repetida)".to_string(), "warning") }
                LocalStatus::Unsupported(w) => { bad += 1; (w.clone(), "error") }
            };
            let r = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&l.track.title))
                .subtitle(glib::markup_escape_text(&format!("{} · {} · {} · {} · {}", l.track.artist, l.track.album, l.track.format, format_bytes(l.track.size), status)))
                .build();
            r.add_css_class(class);
            self.preview.append(&r);
        }
        self.summary.set_text(&if local.is_empty() {
            "Arrastra aquí archivos o carpetas, o usa «Añadir música».".to_string()
        } else {
            format!("{ready} listas ({}) · {dup} duplicadas · {bad} no válidas", format_bytes(bytes))
        });
        self.transfer_btn.set_sensitive(ready > 0);
    }

    pub fn handle(&self, ev: OpEvent) {
        match ev {
            OpEvent::Start { id, title, names, total_bytes } => {
                while let Some(c) = self.ops.first_child() {
                    self.ops.remove(&c);
                }
                let (mut bars, mut labels) = (vec![], vec![]);
                for n in &names {
                    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(6).margin_bottom(6).margin_start(8).margin_end(8).build();
                    let l = gtk::Label::builder().label(n).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
                    let p = gtk::ProgressBar::new();
                    b.append(&l);
                    b.append(&p);
                    self.ops.append(&b);
                    bars.push(p);
                    labels.push(l);
                }
                self.total_bar.set_fraction(0.0);
                self.total_label.set_text(&title);
                self.cancel_btn.set_visible(true);
                *self.state.borrow_mut() = Some(OpState { id, bars, labels, names, started: Instant::now(), total_bytes });
            }
            OpEvent::FileProgress { id, idx, done, total, total_done } => {
                if let Some(s) = self.state.borrow().as_ref().filter(|s| s.id == id) {
                    if let Some(b) = s.bars.get(idx) {
                        b.set_fraction(if total > 0 { done as f64 / total as f64 } else { 1.0 });
                    }
                    let secs = s.started.elapsed().as_secs_f64().max(0.001);
                    self.total_bar.set_fraction(if s.total_bytes > 0 { total_done as f64 / s.total_bytes as f64 } else { 0.0 });
                    self.total_label.set_text(&format!(
                        "{} / {} · {}/s",
                        format_bytes(total_done),
                        format_bytes(s.total_bytes),
                        format_bytes((total_done as f64 / secs) as u64)
                    ));
                }
            }
            OpEvent::FileDone { id, idx, result } => {
                if let Some(s) = self.state.borrow().as_ref().filter(|s| s.id == id) {
                    match result {
                        Ok(()) => {
                            s.bars[idx].set_fraction(1.0);
                            s.labels[idx].set_text(&format!("✔ {}", s.names[idx]));
                        }
                        Err(e) => {
                            s.labels[idx].set_text(&format!("✘ {} — {e}", s.names[idx]));
                            s.labels[idx].add_css_class("error");
                        }
                    }
                }
            }
            OpEvent::Finished { id, ok, failed, cancelled, secs } => {
                if self.state.borrow().as_ref().map(|s| s.id) == Some(id) {
                    self.cancel_btn.set_visible(false);
                    if ok > 0 && failed == 0 && !cancelled {
                        self.total_bar.set_fraction(1.0);
                    }
                    let msg = format!(
                        "{}: {ok} correctas, {failed} con error en {secs:.1} s",
                        if cancelled { "Cancelado" } else { "Terminado" }
                    );
                    self.total_label.set_text(&msg);
                    self.ctx.toast(msg);
                }
            }
        }
    }

    pub fn install_drop(self: &Rc<Self>, target: &impl IsA<gtk::Widget>, on_drop: impl Fn() + 'static) {
        let dt = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let this = self.clone();
        dt.connect_drop(move |_, value, _, _| {
            if let Ok(list) = value.get::<gdk::FileList>() {
                let paths: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
                on_drop();
                this.add_paths(paths);
                return true;
            }
            false
        });
        target.add_controller(dt);
    }
}
