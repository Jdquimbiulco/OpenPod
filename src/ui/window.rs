use super::device_view::DeviceView;
use super::library_view::{GroupedPage, TrackTable};
use super::media_view::MediaView;
use super::transfers_view::TransfersView;
use super::{sidebar, Ctx};
use crate::app::{self, UiMsg};
use crate::core::models::{DeviceState, LibraryScan};
use crate::device::detection;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub fn build(app: &adw::Application) {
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
    header.pack_end(&status);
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
                    UiMsg::Op(ev) => transfers.handle(ev),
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
