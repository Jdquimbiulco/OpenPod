use super::Ctx;
use crate::core::models::{format_bytes, Track};
use crate::library::metadata::read_cover;
use gtk::glib::{self, BoxedAnyObject};
use gtk::prelude::*;
use gtk::{gdk, gio};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Group {
    Artist(String),
    Album(String, String),
}

fn track_of(o: &glib::Object) -> Track {
    o.downcast_ref::<BoxedAnyObject>().unwrap().borrow::<Track>().clone()
}

fn text_column(
    title: &str,
    expand: bool,
    getter: fn(&Track) -> String,
    cmp: fn(&Track, &Track) -> Ordering,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let l = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        item.set_child(Some(&l));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let obj = item.item().unwrap();
        let l = item.child().and_downcast::<gtk::Label>().unwrap();
        l.set_text(&getter(&track_of(&obj)));
    });
    let col = gtk::ColumnViewColumn::new(Some(title), Some(factory));
    col.set_expand(expand);
    col.set_resizable(true);
    let sorter = gtk::CustomSorter::new(move |a, b| cmp(&track_of(a), &track_of(b)).into());
    col.set_sorter(Some(&sorter));
    col
}

fn ci(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

pub struct TrackTable {
    pub widget: gtk::Box,
    store: gio::ListStore,
    filter: gtk::CustomFilter,
    query: Rc<RefCell<String>>,
    group: Rc<RefCell<Option<Group>>>,
}

impl TrackTable {
    pub fn new(ctx: Rc<Ctx>, with_dup_toggle: bool) -> Rc<Self> {
        let store = gio::ListStore::new::<BoxedAnyObject>();
        let query = Rc::new(RefCell::new(String::new()));
        let group: Rc<RefCell<Option<Group>>> = Rc::new(RefCell::new(None));
        let dup_only = Rc::new(Cell::new(false));

        let filter = {
            let (q, g, d) = (query.clone(), group.clone(), dup_only.clone());
            gtk::CustomFilter::new(move |o| {
                let t = track_of(o);
                if d.get() && !t.duplicate {
                    return false;
                }
                match &*g.borrow() {
                    Some(Group::Artist(a)) if &t.artist != a => return false,
                    Some(Group::Album(al, ar)) if &t.album != al || &t.artist != ar => return false,
                    _ => {}
                }
                let q = q.borrow();
                q.is_empty()
                    || [&t.title, &t.artist, &t.album, &t.genre]
                        .iter()
                        .any(|f| f.to_lowercase().contains(q.as_str()))
            })
        };
        let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));

        let view = gtk::ColumnView::builder().show_column_separators(false).show_row_separators(true).hexpand(true).vexpand(true).build();
        view.append_column(&text_column("Título", true, |t| t.title.clone(), |a, b| ci(&a.title, &b.title)));
        view.append_column(&text_column("Artista", true, |t| t.artist.clone(), |a, b| ci(&a.artist, &b.artist)));
        view.append_column(&text_column("Álbum", true, |t| t.album.clone(), |a, b| ci(&a.album, &b.album)));
        view.append_column(&text_column("Género", false, |t| t.genre.clone(), |a, b| ci(&a.genre, &b.genre)));
        view.append_column(&text_column("Duración", false, |t| t.duration_text(), |a, b| a.duration_ms.cmp(&b.duration_ms)));
        view.append_column(&text_column("Formato", false, |t| t.format.clone(), |a, b| ci(&a.format, &b.format)));
        let sorted = gtk::SortListModel::new(Some(filtered), view.sorter());
        let selection = gtk::MultiSelection::new(Some(sorted));
        view.set_model(Some(&selection));

        // Barra superior
        let search = gtk::SearchEntry::builder().placeholder_text("Buscar por título, artista, álbum o género…").hexpand(true).build();
        let dup_btn = gtk::ToggleButton::with_label("Solo duplicados");
        dup_btn.set_visible(with_dup_toggle);
        let export_btn = gtk::Button::with_label("Exportar al PC…");
        export_btn.set_tooltip_text(Some("Copia las canciones seleccionadas del iPod a una carpeta del PC (verificado con SHA-256)"));
        export_btn.set_sensitive(false);
        let top = gtk::Box::builder().spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
        top.append(&search);
        top.append(&dup_btn);
        top.append(&export_btn);

        // Barra inferior: carátula (tamaño fijo 56×56) + detalle + contador
        let cover = gtk::Image::builder()
            .icon_name("audio-x-generic-symbolic")
            .pixel_size(56)
            .width_request(56)
            .height_request(56)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["card", "media-thumb"])
            .build();
        let detail = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let count = gtk::Label::builder().css_classes(["dim-label"]).build();
        let bottom = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(10).margin_end(10).build();
        bottom.append(&cover);
        bottom.append(&detail);
        bottom.append(&count);

        let scroller = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&top);
        widget.append(&scroller);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&bottom);

        let this = Rc::new(Self { widget, store, filter: filter.clone(), query: query.clone(), group });

        {
            let (q, f) = (query, filter.clone());
            search.connect_search_changed(move |s| {
                *q.borrow_mut() = s.text().to_lowercase();
                f.changed(gtk::FilterChange::Different);
            });
        }
        {
            let (d, f) = (dup_only, filter);
            dup_btn.connect_toggled(move |b| {
                d.set(b.is_active());
                f.changed(gtk::FilterChange::Different);
            });
        }
        let selected = {
            let sel = selection.clone();
            move || -> Vec<Track> {
                let bs = sel.selection();
                (0..sel.n_items()).filter(|i| bs.contains(*i)).filter_map(|i| sel.item(i)).map(|o| track_of(&o)).collect()
            }
        };
        {
            let sel = selected.clone();
            let ctx = ctx.clone();
            export_btn.connect_clicked(move |_| ctx.export(sel()));
        }
        {
            let generation = Rc::new(Cell::new(0u64));
            let (cover, detail, export_btn, ctx) = (cover.clone(), detail.clone(), export_btn.clone(), ctx.clone());
            let sel_fn = selected.clone();
            selection.connect_selection_changed(move |_, _, _| {
                let sel = sel_fn();
                export_btn.set_sensitive(!sel.is_empty());
                cover.set_icon_name(Some("audio-x-generic-symbolic"));
                generation.set(generation.get() + 1);
                match sel.len() {
                    0 => detail.set_text(""),
                    1 => {
                        let t = &sel[0];
                        detail.set_text(&format!("{} — {} · {} · {} · {}", t.title, t.artist, t.album, t.format, format_bytes(t.size)));
                        if let Some(root) = ctx.mount.borrow().clone() {
                            let path = root.join(&t.rel_path);
                            let (ctx_tx, rx) = async_channel::bounded::<Option<Vec<u8>>>(1);
                            std::thread::spawn(move || {
                                let _ = ctx_tx.send_blocking(read_cover(&path));
                            });
                            let (cover, g, now) = (cover.clone(), generation.clone(), generation.get());
                            glib::spawn_future_local(async move {
                                if let Ok(Some(bytes)) = rx.recv().await {
                                    if g.get() == now {
                                        if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
                                            cover.set_paintable(Some(&tex));
                                        }
                                    }
                                }
                            });
                        }
                    }
                    n => {
                        let bytes: u64 = sel.iter().map(|t| t.size).sum();
                        detail.set_text(&format!("{n} canciones seleccionadas · {}", format_bytes(bytes)));
                    }
                }
            });
        }
        {
            let (count, sel) = (count, selection.clone());
            let update = move |m: &gtk::MultiSelection| count.set_text(&format!("{} canciones", m.n_items()));
            update(&sel);
            selection.connect_items_changed(move |m, _, _, _| update(m));
        }
        this
    }

    pub fn set_tracks(&self, tracks: &[Track]) {
        self.store.remove_all();
        let objs: Vec<BoxedAnyObject> = tracks.iter().cloned().map(BoxedAnyObject::new).collect();
        self.store.extend_from_slice(&objs);
    }

    pub fn append_tracks(&self, tracks: &[Track]) {
        let objs: Vec<BoxedAnyObject> = tracks.iter().cloned().map(BoxedAnyObject::new).collect();
        self.store.extend_from_slice(&objs);
    }

    pub fn set_group(&self, g: Option<Group>) {
        *self.group.borrow_mut() = g;
        self.filter.changed(gtk::FilterChange::Different);
    }

    #[allow(dead_code)]
    pub fn query(&self) -> String {
        self.query.borrow().clone()
    }
}

/// Página Artistas / Álbumes: lista de grupos a la izquierda y tabla filtrada a la derecha.
pub struct GroupedPage {
    pub widget: gtk::Paned,
    list: gtk::ListBox,
    table: Rc<TrackTable>,
    groups: Rc<RefCell<Vec<Option<Group>>>>,
    albums: bool,
}

impl GroupedPage {
    pub fn new(ctx: Rc<Ctx>, albums: bool) -> Self {
        let table = TrackTable::new(ctx, false);
        let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
        let scroller = gtk::ScrolledWindow::builder().child(&list).width_request(280).build();
        let widget = gtk::Paned::builder().start_child(&scroller).end_child(&table.widget).position(300).shrink_start_child(false).build();
        let groups: Rc<RefCell<Vec<Option<Group>>>> = Rc::new(RefCell::new(vec![]));
        {
            let (t, g) = (table.clone(), groups.clone());
            list.connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    t.set_group(g.borrow().get(r.index() as usize).cloned().flatten());
                }
            });
        }
        Self { widget, list, table, groups, albums }
    }

    pub fn set_tracks(&self, tracks: &[Track]) {
        self.table.set_tracks(tracks);
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        let mut map: BTreeMap<(String, String), usize> = BTreeMap::new();
        for t in tracks {
            let key = if self.albums { (t.album.to_lowercase(), t.artist.clone()) } else { (t.artist.to_lowercase(), t.artist.clone()) };
            *map.entry(key).or_default() += 1;
        }
        let mut groups = vec![None];
        let mut labels = vec![format!("Todas ({})", tracks.len())];
        for ((key, artist), n) in &map {
            if self.albums {
                let album = tracks.iter().find(|t| t.artist == *artist && t.album.to_lowercase() == *key).map(|t| t.album.clone()).unwrap_or_default();
                labels.push(format!("{album} — {artist} ({n})"));
                groups.push(Some(Group::Album(album, artist.clone())));
            } else {
                labels.push(format!("{artist} ({n})"));
                groups.push(Some(Group::Artist(artist.clone())));
            }
        }
        for l in labels {
            let lbl = gtk::Label::builder().label(l).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).margin_top(6).margin_bottom(6).margin_start(6).build();
            self.list.append(&lbl);
        }
        *self.groups.borrow_mut() = groups;
        if let Some(r) = self.list.row_at_index(0) {
            self.list.select_row(Some(&r));
        }
    }
}
