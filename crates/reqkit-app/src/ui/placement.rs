use super::*;
use crate::engine::Placement;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    New,
    Move,
    Copy,
}

pub(super) struct Destination {
    mode: Mode,
    collection: String,
    folder: Option<String>,
    name: String,
    method: HttpMethod,
    source: String,
    error: String,
    back: usize,
}
impl App {
    pub(super) fn start_placement(&mut self, mode: Mode) {
        let (collection, folder, source) = if mode == Mode::New {
            if self.dialog == 19 {
                (
                    self.lib.collection.id.clone(),
                    Some(self.item_id.clone()),
                    String::new(),
                )
            } else {
                (self.item_id.clone(), None, String::new())
            }
        } else {
            let Some(r) = self.lib.requests.iter().find(|r| r.id == self.item_id) else {
                self.name_error = "Permintaan tidak ditemukan.".into();
                return;
            };
            let collection = self
                .lib
                .collections
                .iter()
                .find(|c| c.id == r.collection_id)
                .map(|c| c.name.as_str())
                .unwrap_or_default();
            (
                r.collection_id.clone(),
                r.group_id.clone(),
                format!("{}  {}  ·  {}", method_label(r), r.name, collection),
            )
        };
        self.destination = Some(Destination {
            mode,
            collection,
            folder,
            source,
            name: String::new(),
            method: HttpMethod::Get,
            error: String::new(),
            back: self.dialog,
        });
        self.dialog = 32;
    }
    fn confirm_placement(&mut self, d: &Destination) -> Result<(), String> {
        let action = match d.mode {
            Mode::New => Placement::New(&d.name, d.method.clone()),
            Mode::Move => Placement::Move(&self.item_id),
            Mode::Copy => Placement::Copy(&self.item_id),
        };
        let req = self
            .lib
            .place_request(action, &d.collection, d.folder.clone())?;
        self.lib.collection = self
            .lib
            .collections
            .iter()
            .find(|c| c.id == d.collection)
            .unwrap()
            .clone();
        if let Some(id) = &d.folder {
            self.ws.folded.remove(id);
        }
        self.search.clear();
        self.remembered.clear();
        self.side = true;
        self.dialog = 0;
        let name = &self.lib.collection.name;
        self.msg = match d.mode {
            Mode::New => format!("{} dibuat di {name}. Isi URL lalu simpan.", req.name),
            Mode::Copy => format!("{} disalin ke {name}", req.name),
            Mode::Move => format!("{} dipindahkan ke {name}", req.name),
        };
        if d.mode == Mode::Move {
            for tab in &mut self.tabs {
                if tab.req.id == req.id {
                    tab.req.collection_id.clone_from(&req.collection_id);
                    tab.req.group_id.clone_from(&req.group_id);
                    tab.req.sort_order = req.sort_order;
                }
            }
        } else if d.mode == Mode::New {
            if self.tabs.len() < 8 {
                self.tabs.push(Draft::from(req));
                self.active = self.tabs.len() - 1;
            } else {
                self.msg = format!(
                    "{} tersimpan di {name}. Tutup satu tab untuk membukanya.",
                    req.name
                );
            }
        }
        Ok(())
    }
    pub(super) fn placement_dialog(&mut self, ctx: &Context) {
        let Some(mut d) = self.destination.take() else {
            self.dialog = 0;
            return;
        };
        let size = ctx.screen_rect().size();
        let mut cancel = false;
        let mut commit = false;
        let modal=Modal::new(Id::new("request_destination")).show(ctx,|ui|{
            let w = modal_width(size, 510.);
            ui.set_width(w);
            ui.set_max_width(w);
            let (title,action)=match d.mode{
                Mode::New=>("Permintaan baru","Buat permintaan"),
                Mode::Move=>("Pindahkan permintaan","Pindahkan"),
                Mode::Copy=>("Salin permintaan","Salin"),
            };
            if modal_header(ui, title, true) {
                cancel = true;
            }
            ScrollArea::vertical().max_height((size.y - 200.).max(140.)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if d.mode==Mode::New{
                    edit(ui,&mut d.name,"Nama permintaan");
                    ui.horizontal_wrapped(|ui|{
                        for m in HttpMethod::all(){
                            if ui.add(Button::new(RichText::new(m.as_str()).color(method_color(m))).selected(&d.method==m)).clicked(){d.method=m.clone()}
                        }
                    });
                }else{
                    ui.add(Label::new(&d.source).truncate());
                    ui.colored_label(colors().dim,if d.mode==Mode::Move{"Perubahan yang belum disimpan tetap ada di tab terbuka."}else{"Salinan memakai versi terakhir yang disimpan. Permintaan asli tetap di tempatnya."});
                }
                ui.strong("Koleksi tujuan");
                let name=self.lib.collections.iter().find(|c|c.id==d.collection).map(|c|c.name.as_str()).unwrap_or_default();
                ComboBox::from_id_salt("dest_collection").width(ui.available_width()-8.).selected_text(name).show_ui(ui,|ui|{
                    for c in &self.lib.collections{
                        if ui.selectable_value(&mut d.collection,c.id.clone(),&c.name).changed(){d.folder=None;d.error.clear();}
                    }
                });
                let folders=self.lib.folders(&d.collection);
                if !folders.is_empty(){
                    ui.label("Folder tujuan");
                    let label=folders.iter().find(|(id,_)|Some(id)==d.folder.as_ref()).map(|(_,s)|s.as_str()).unwrap_or("Tanpa folder");
                    ComboBox::from_id_salt("dest_folder").width(ui.available_width()-8.).selected_text(label).show_ui(ui,|ui|{
                        ui.selectable_value(&mut d.folder,None,"Tanpa folder");
                        for (id,path) in folders{ui.selectable_value(&mut d.folder,Some(id),path);}
                    });
                }
                if d.mode==Mode::New{ui.colored_label(colors().dim,"URL dan detail lainnya bisa diisi setelah dibuat.");}
            });
            if !d.error.is_empty() {
                ui.colored_label(colors().fail, &d.error);
            }
            modal_footer(ui, |ui| {
                commit = ui.add(primary(action)).clicked();
                cancel = ui.add(secondary("Batal")).clicked();
            });
        });
        if cancel || modal.backdrop_response.clicked() {
            self.dialog = d.back;
            return;
        }
        if commit {
            match self.confirm_placement(&d) {
                Ok(()) => {
                    ctx.request_repaint();
                    return;
                }
                Err(e) => d.error = e,
            }
        }
        self.destination = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_move_and_copy_keep_unsaved_tab_separate() {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&path).unwrap();
        let mut app = App::new(&path).unwrap();
        let first = app.lib.collection.id.clone();
        app.lib.create("Staging").unwrap();
        let second = app.lib.collection.id.clone();
        app.lib.folder(&second, "Parent", None).unwrap();
        let parent = app.lib.folders(&second)[0].0.clone();
        app.lib.folder(&parent, "Child", None).unwrap();
        let child = app.lib.folders(&second)[1].0.clone();
        let mut dest = Destination {
            mode: Mode::New,
            collection: first.clone(),
            folder: None,
            name: "Produk".into(),
            method: HttpMethod::Patch,
            source: String::new(),
            error: String::new(),
            back: 6,
        };
        app.confirm_placement(&dest).unwrap();
        let tab = &mut app.tabs[app.active];
        assert_eq!(tab.req.collection_id, first);
        assert_eq!(tab.req.method, HttpMethod::Patch);
        tab.req.url = "https://example.org/products".into();
        tab.req.body_type = BodyType::Json;
        tab.req.body = "{}".into();
        tab.req.test_script = "print(\"ok\")".into();
        app.lib.save(tab.prepare().unwrap()).unwrap();
        app.item_id = tab.req.id.clone();
        tab.req.body = "{\"draft\":true}".into();
        dest.collection = second.clone();
        dest.folder = Some(child.clone());
        dest.mode = Mode::Copy;
        app.confirm_placement(&dest).unwrap();
        app.confirm_placement(&dest).unwrap();
        assert_eq!(app.lib.requests.len(), 3);
        assert_eq!(app.tabs[app.active].req.collection_id, first);
        let copy = &app.lib.requests[1];
        assert_eq!(copy.name, "Produk");
        assert_ne!(copy.id, app.item_id);
        assert_eq!(copy.body, "{}");
        assert_eq!(copy.test_script, "print(\"ok\")");
        assert_eq!(app.lib.requests[2].name, "Produk (Salinan)");
        dest.mode = Mode::Move;
        app.confirm_placement(&dest).unwrap();
        assert_eq!(app.lib.requests.len(), 3);
        assert_eq!(
            app.tabs[app.active].req.group_id.as_deref(),
            Some(child.as_str())
        );
        assert!(app.confirm_placement(&dest).is_err());
        app.lib
            .autosave(&app.tabs, app.active, &mut app.remembered)
            .unwrap();
        let id = app.item_id.clone();
        drop(app);
        let app = App::new(&path).unwrap();
        let saved = app.lib.requests.iter().find(|r| r.id == id).unwrap();
        assert_eq!(saved.collection_id, second);
        assert_eq!(saved.body, "{}");
        assert_eq!(saved.group_id.as_deref(), Some(child.as_str()));
        assert!(app.lib.requests.iter().all(|r| r.collection_id != first));
        let tab = &app.tabs[app.active];
        assert_eq!(tab.req.id, id);
        assert_eq!(tab.req.body, "{\"draft\":true}");
        assert_eq!(tab.req.collection_id, second);
        drop(app);
        std::fs::remove_dir_all(path).unwrap();
    }
}
