use super::device_view::DeviceView;
use super::library_view::{GroupedPage, TrackTable};
use super::media_view::MediaView;
use super::transfers_view::TransfersView;
use super::{sidebar, Ctx};
use crate::app::{self, UiMsg};
use crate::core::models::{DeviceState, LibraryScan};
use crate::device::detection;
use crate::sync::OpEvent;
use adw::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const APP_CSS: &str = "
.media-card {
    border-radius: 10px;
}
.media-thumb {
    border-radius: 8px;
}
.media-thumb-bg {
    background-color: alpha(@window_fg_color, 0.08);
}
.media-badge {
    background-color: rgba(0, 0, 0, 0.72);
    color: #ffffff;
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 11px;
    font-weight: 700;
}
.progress-pill {
    padding: 2px 10px;
    border-radius: 999px;
}
";

fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Indicador circular de progreso global visible en la barra superior durante cualquier transferencia.
struct GlobalProgress {
    button: gtk::Button,
    ring: gtk::DrawingArea,
    label: gtk::Label,
    fraction: Rc<Cell<f64>>,
    total_bytes: Cell<u64>,
    total_files: Cell<usize>,
    done_files: Cell<usize>,
}

impl GlobalProgress {
    fn new() -> Self {
        let fraction = Rc::new(Cell::new(0.0f64));
        let ring = gtk::DrawingArea::builder()
            .content_width(22)
            .content_height(22)
            .valign(gtk::Align::Center)
            .build();
        {
            let frac = fraction.clone();
            ring.set_draw_func(move |_, cr, w, h| {
                let cx = w as f64 / 2.0;
                let cy = h as f64 / 2.0;
                let r = (w.min(h) as f64 / 2.0) - 2.5;
                let f = frac.get().clamp(0.0, 1.0);

                // Pista de fondo
                cr.set_line_width(2.8);
                cr.set_source_rgba(0.6, 0.6, 0.65, 0.30);
                cr.arc(cx, cy, r, 0.0, 2.0 * PI);
                let _ = cr.stroke();

                // Arco de progreso (empieza arriba, -PI/2)
                if f > 0.001 {
                    cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
                    cr.arc(cx, cy, r, -PI / 2.0, -PI / 2.0 + 2.0 * PI * f);
                    let _ = cr.stroke();
                }
            });
        }

        let label = gtk::Label::builder()
            .css_classes(["caption-heading", "numeric"])
            .label("0%")
            .build();
        let box_inner = gtk::Box::builder().spacing(7).build();
        box_inner.append(&ring);
        box_inner.append(&label);

        let button = gtk::Button::builder()
            .child(&box_inner)
            .css_classes(["flat", "progress-pill"])
            .tooltip_text("Transferencia en curso — clic para ver detalles o cancelar")
            .visible(false)
            .build();

        Self {
            button,
            ring,
            label,
            fraction,
            total_bytes: Cell::new(0),
            total_files: Cell::new(0),
            done_files: Cell::new(0),
        }
    }

    fn update(&self, ev: &OpEvent) {
        match ev {
            OpEvent::Start { names, total_bytes, .. } => {
                self.total_bytes.set(*total_bytes);
                self.total_files.set(names.len());
                self.done_files.set(0);
                self.fraction.set(0.0);
                self.label.set_text(&format!("0% · 0/{}", names.len()));
                self.button.set_visible(true);
                self.ring.queue_draw();
            }
            OpEvent::FileProgress { total_done, .. } => {
                let tb = self.total_bytes.get();
                let f = if tb > 0 {
                    (*total_done as f64 / tb as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.fraction.set(f);
                self.label.set_text(&format!(
                    "{:.0}% · {}/{}",
                    f * 100.0,
                    self.done_files.get(),
                    self.total_files.get()
                ));
                self.ring.queue_draw();
            }
            OpEvent::FileDone { .. } => {
                let d = self.done_files.get() + 1;
                self.done_files.set(d);
                let tf = self.total_files.get().max(1);
                if self.total_bytes.get() == 0 {
                    self.fraction.set((d as f64 / tf as f64).clamp(0.0, 1.0));
                }
                self.label.set_text(&format!(
                    "{:.0}% · {d}/{}",
                    self.fraction.get() * 100.0,
                    self.total_files.get()
                ));
                self.ring.queue_draw();
            }
            OpEvent::Finished { .. } => {
                self.fraction.set(1.0);
                self.ring.queue_draw();
                self.button.set_visible(false);
            }
        }
    }
}

pub fn build(app: &adw::Application) {
    install_css();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("OpenPod Manager")
        .default_width(1180)
        .default_height(740)
        .build();
    let (tx, rx) = async_channel::unbounded::<UiMsg>();
    let ctx = Rc::new(Ctx {
        tx: tx.clone(),
        window: window.clone().upcast(),
        mount: RefCell::new(None),
        udid: RefCell::new(String::new()),
        tracks: RefCell::new(vec![]),
        next_op: Cell::new(0),
        cancel: RefCell::new(Arc::new(AtomicBool::new(false))),
    });

    // Páginas
    let library = TrackTable::new(ctx.clone(), false);
    let artists = GroupedPage::new(ctx.clone(), false);
    let albums = GroupedPage::new(ctx.clone(), true);
    let songs = TrackTable::new(ctx.clone(), true);
    let media = MediaView::new(ctx.clone());
    let transfers = TransfersView::new(ctx.clone());
    let device = Rc::new(DeviceView::new());

    let inner = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    inner.add_named(&library.widget, Some("biblioteca"));
    inner.add_named(&artists.widget, Some("artistas"));
    inner.add_named(&albums.widget, Some("albumes"));
    inner.add_named(&songs.widget, Some("canciones"));
    inner.add_named(&media.widget, Some("media"));
    inner.add_named(&transfers.widget, Some("transferencias"));
    inner.add_named(&device.widget, Some("dispositivo"));

    let empty = adw::StatusPage::builder()
        .icon_name("multimedia-player-symbolic")
        .title("Conecta tu iPod para comenzar")
        .description("Conéctalo por USB y desbloquéalo.")
        .build();
    let empty_btn = gtk::Button::builder().halign(gtk::Align::Center).css_classes(["suggested-action", "pill"]).visible(false).build();
    empty.set_child(Some(&empty_btn));

    let outer = gtk::Stack::new();
    outer.add_named(&empty, Some("empty"));
    outer.add_named(&inner, Some("main"));

    let side = sidebar::build();
    let side_scroll = gtk::ScrolledWindow::builder().child(&side).width_request(210).hscrollbar_policy(gtk::PolicyType::Never).build();

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&outer));
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&side_scroll);
    body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    body.append(&toasts);
    toasts.set_hexpand(true);

    let header = adw::HeaderBar::new();
    let status = gtk::Label::builder().css_classes(["dim-label"]).build();
    let global_prog = Rc::new(GlobalProgress::new());
    header.pack_end(&status);
    header.pack_end(&global_prog.button);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&header);
    tv.set_content(Some(&body));
    window.set_content(Some(&tv));

    let connected = Rc::new(Cell::new(false));
    let scanned_udid = Rc::new(RefCell::new(String::new()));
    let last_scan: Rc<RefCell<Option<LibraryScan>>> = Rc::new(RefCell::new(None));

    // Visibilidad según estado del dispositivo y página elegida.
    let refresh: Rc<dyn Fn()> = {
        let (side, outer, inner, connected) = (side.clone(), outer.clone(), inner.clone(), connected.clone());
        Rc::new(move || {
            let id = side.selected_row().map(|r| r.widget_name().to_string()).unwrap_or_else(|| "biblioteca".into());
            if connected.get() || id == "transferencias" {
                inner.set_visible_child_name(&id);
                outer.set_visible_child_name("main");
            } else {
                outer.set_visible_child_name("empty");
            }
        })
    };
    {
        let r = refresh.clone();
        side.connect_row_selected(move |_, _| r());
    }
    sidebar::select(&side, "biblioteca");

    {
        let (side, r) = (side.clone(), refresh.clone());
        global_prog.button.connect_clicked(move |_| {
            sidebar::select(&side, "transferencias");
            r();
        });
    }

    // Soltar archivos en cualquier punto de la ventana → Transferencias
    {
        let (side, r) = (side.clone(), refresh.clone());
        transfers.install_drop(&body, move || {
            sidebar::select(&side, "transferencias");
            r();
        });
    }

    // Actualizar biblioteca
    let start_scan: Rc<dyn Fn()> = {
        let (ctx, tx) = (ctx.clone(), tx.clone());
        Rc::new(move || {
            let (Some(root), udid) = (ctx.mount.borrow().clone(), ctx.udid.borrow().clone()) else { return };
            let tx = tx.clone();
            let root2 = root.clone();
            let udid2 = udid.clone();
            let tx_media = tx.clone();
            std::thread::spawn(move || {
                let mscan = crate::media::scan_media(&root2);
                let _ = tx_media.send_blocking(UiMsg::Media(udid2, mscan));
            });
            std::thread::spawn(move || {
                let t2 = tx.clone();
                let t3 = tx.clone();
                let u2 = udid.clone();
                let scan = crate::library::scanner::scan(&root, &udid, &move |d, t| {
                    let _ = t2.send_blocking(UiMsg::ScanProgress(d, t));
                }, &move |batch| {
                    let _ = t3.send_blocking(UiMsg::Tracks(u2.clone(), batch));
                });
                let _ = tx.send_blocking(UiMsg::Library(udid, scan));
            });
        })
    };
    {
        let (s, st) = (start_scan.clone(), status.clone());
        device.refresh_btn.connect_clicked(move |_| {
            st.set_text("Explorando biblioteca…");
            s();
        });
    }

    // Bucle de mensajes
    let empty_btn_handler: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    glib::spawn_future_local({
        let ctx = ctx.clone();
        let tx = tx.clone();
        let window = window.clone();
        async move {
            while let Ok(msg) = rx.recv().await {
                match msg {
                    UiMsg::Toast(s) => toasts.add_toast(adw::Toast::new(&s)),
                    UiMsg::Op(ev) => {
                        global_prog.update(&ev);
                        transfers.handle(ev);
                    }
                    UiMsg::RefreshLibrary => {
                        status.set_text("Actualizando biblioteca…");
                        start_scan();
                    }
                    UiMsg::ScanProgress(d, t) => status.set_text(&format!("Explorando biblioteca… {d}/{t}")),
                    UiMsg::Tracks(udid, batch) => {
                        if *ctx.udid.borrow() == udid {
                            if batch.is_empty() {
                                library.set_tracks(&[]);
                                songs.set_tracks(&[]);
                            }
                            library.append_tracks(&batch);
                            songs.append_tracks(&batch);
                        }
                    }
                    UiMsg::Media(udid, mscan) => {
                        if *ctx.udid.borrow() == udid {
                            media.set_scan(Some(mscan));
                        }
                    }
                    UiMsg::Library(udid, scan) => {
                        if *ctx.udid.borrow() != udid {
                            continue;
                        }
                        status.set_text("");
                        library.set_tracks(&scan.tracks);
                        songs.set_tracks(&scan.tracks);
                        artists.set_tracks(&scan.tracks);
                        albums.set_tracks(&scan.tracks);
                        device.set_library(Some(&scan));
                        *ctx.tracks.borrow_mut() = scan.tracks.clone();
                        toasts.add_toast(adw::Toast::new(&format!("{} canciones cargadas", scan.tracks.len())));
                        *last_scan.borrow_mut() = Some(scan);
                    }
                    UiMsg::Device(state) => {
                        if let Some(id) = empty_btn_handler.borrow_mut().take() {
                            empty_btn.disconnect(id);
                        }
                        empty_btn.set_visible(false);
                        let was_connected = connected.get();
                        connected.set(matches!(state, DeviceState::Connected(..)));
                        match state {
                            DeviceState::NoDevice => {
                                empty.set_title("Conecta tu iPod para comenzar");
                                empty.set_description(Some("Conéctalo por USB y desbloquéalo."));
                            }
                            DeviceState::Detected(u) => {
                                empty.set_title("Dispositivo detectado");
                                empty.set_description(Some(&format!("Comprobando emparejamiento de {u}…")));
                            }
                            DeviceState::PairingRequired(u) => {
                                empty.set_title("Emparejamiento requerido");
                                empty.set_description(Some("Desbloquea el iPod y pulsa «Confiar» cuando aparezca el aviso."));
                                empty_btn.set_label("Emparejar");
                                empty_btn.set_visible(true);
                                let tx = tx.clone();
                                let id = empty_btn.connect_clicked(move |_| {
                                    let (u, tx) = (u.clone(), tx.clone());
                                    std::thread::spawn(move || {
                                        let m = match detection::request_pairing(&u) {
                                            Ok(o) => o,
                                            Err(e) => format!("Emparejamiento no completado: {e}"),
                                        };
                                        let _ = tx.send_blocking(UiMsg::Toast(m));
                                    });
                                });
                                *empty_btn_handler.borrow_mut() = Some(id);
                            }
                            DeviceState::Error(e) => {
                                empty.set_title("Error de conexión");
                                empty.set_description(Some(&e));
                            }
                            DeviceState::Connected(info, mount) => {
                                header_title(&window, &info.name);
                                *ctx.mount.borrow_mut() = Some(mount);
                                *ctx.udid.borrow_mut() = info.udid.clone();
                                device.set_info(&info);
                                if *scanned_udid.borrow() != info.udid || !was_connected {
                                    *scanned_udid.borrow_mut() = info.udid.clone();
                                    status.set_text("Explorando biblioteca…");
                                    start_scan();
                                }
                            }
                        }
                        if !connected.get() {
                            *ctx.mount.borrow_mut() = None;
                            scanned_udid.borrow_mut().clear();
                            ctx.tracks.borrow_mut().clear();
                            for t in [&library, &songs] {
                                t.set_tracks(&[]);
                            }
                            artists.set_tracks(&[]);
                            albums.set_tracks(&[]);
                            media.set_scan(None);
                            device.set_library(None);
                            status.set_text("");
                            header_title(&window, "");
                        }
                        refresh();
                    }
                }
            }
        }
    });

    app::spawn_monitor(tx);
    window.present();
}

fn header_title(w: &adw::ApplicationWindow, name: &str) {
    w.set_title(Some(&if name.is_empty() { "OpenPod Manager".to_string() } else { format!("OpenPod Manager — {name}") }));
}
