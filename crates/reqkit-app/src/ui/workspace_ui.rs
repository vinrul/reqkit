use super::*;
use rustman_core::domain::history::HistorySummary;

#[derive(Default)]
pub(super) struct Workspace {
    pub group: Option<String>,
    pub parent: String,
    pub env_json: String,
    pub history: Vec<HistorySummary>,
    pub folded: std::collections::HashSet<String>,
}
impl App {
    pub(super) fn tools(&mut self, ui: &mut Ui) {
        let name = self
            .lib
            .active_env()
            .map(|e| e.name.as_str())
            .unwrap_or("Pilih");
        if ui
            .add_sized(
                [162., 40.],
                Button::new(RichText::new(format!("Env · {name}")).color(colors().accent))
                    .truncate(),
            )
            .clicked()
        {
            self.dialog = 11;
            self.name_error.clear();
        }
        if ui.button("Riwayat").clicked() {
            match self.lib.history() {
                Ok(rows) => {
                    self.ws.history = rows;
                    self.dialog = 14;
                    self.name_error.clear();
                }
                Err(e) => self.msg = e,
            }
        }
    }
    fn env_list(&mut self, ui: &mut Ui) {
        ui.heading("Environment");
        ui.label("Gunakan {{base}} di URL. Variabel tab dengan nama sama diutamakan.");
        ui.horizontal(|ui| {
            if ui.add(primary("+ Environment")).clicked() {
                self.item_id.clear();
                self.new_name.clear();
                self.ws.env_json = "{}".into();
                self.dialog = 12;
            }
            if ui.button("Nonaktifkan").clicked() {
                let result = self.lib.activate(None);
                self.finish(result, 0);
            }
        });
        let mut activate = None;
        ScrollArea::vertical().max_height(265.).show(ui, |ui| {
            for e in &self.lib.envs {
                ui.horizontal(|ui| {
                    let label = if e.is_active {
                        format!("Aktif · {}", e.name)
                    } else {
                        e.name.clone()
                    };
                    if ui
                        .add_sized(
                            [ui.available_width() - 160., 42.],
                            Button::new(label).selected(e.is_active).truncate(),
                        )
                        .clicked()
                    {
                        activate = Some(e.id.clone());
                    }
                    if ui.button("Edit").clicked() {
                        self.item_id = e.id.clone();
                        self.new_name = e.name.clone();
                        self.ws.env_json =
                            serde_json::to_string_pretty(&e.variables).unwrap_or_default();
                        self.dialog = 12;
                    }
                    if ui.button("Hapus").clicked() {
                        self.item_id = e.id.clone();
                        self.new_name = e.name.clone();
                        self.dialog = 13;
                    }
                });
            }
        });
        if let Some(id) = activate {
            let result = self.lib.activate(Some(&id));
            self.finish(result, 0);
        }
    }
    fn finish(&mut self, result: Result<(), String>, next: usize) {
        match result {
            Ok(()) => {
                self.dialog = next;
                self.name_error.clear();
            }
            Err(e) => self.name_error = e,
        }
    }
    fn history_list(&mut self, ui: &mut Ui) {
        ui.heading("Riwayat");
        ui.label(
            "100 pengiriman terakhir · Ketuk untuk membuka draft baru dengan environment aktif.",
        );
        if self.ws.history.is_empty() {
            ui.label("Belum ada pengiriman.");
            return;
        }
        let mut open = None;
        ScrollArea::vertical()
            .max_height((ui.ctx().screen_rect().height() - 220.).clamp(100., 460.))
            .show(ui, |ui| {
                for h in &self.ws.history {
                    let status = if h.status == 0 {
                        "Gagal".into()
                    } else {
                        h.status.to_string()
                    };
                    let color = h
                        .method
                        .parse()
                        .map(|m| method_color(&m))
                        .unwrap_or(colors().dim);
                    let minutes = (rustman_core::time::now_millis() - h.timestamp).max(0) / 60000;
                    let age = match minutes {
                        0 => "Baru saja".into(),
                        1..60 => format!("{minutes} mnt lalu"),
                        60..1440 => format!("{} jam lalu", minutes / 60),
                        _ => format!("{} hari lalu", minutes / 1440),
                    };
                    let label = format!(
                        "{age}   ·   {status}   ·   {} ms   ·   {}  {}",
                        h.duration_ms, h.method, h.url
                    );
                    if ui
                        .add_sized(
                            [ui.available_width(), 44.],
                            Button::new(RichText::new(label).color(color)).truncate(),
                        )
                        .clicked()
                    {
                        open = Some(h.id.clone());
                    }
                }
            });
        if ui.button("Bersihkan riwayat").clicked() {
            self.dialog = 15;
        }
        if let Some(id) = open {
            if self.tabs.len() >= 8 {
                self.name_error = "Tutup satu tab dulu.".into();
                return;
            }
            match self.lib.replay(&id) {
                Ok(d) => {
                    self.add(d);
                    self.dialog = 0;
                }
                Err(e) => self.name_error = e,
            }
        }
    }
    pub(super) fn workspace_dialog(&mut self, ctx: &Context) {
        let which = self.dialog;
        Modal::new(Id::new(("workspace",which))).show(ctx,|ui|{
            ui.set_width((ctx.screen_rect().width()-48.).min(580.));
            match which{
                11=>self.env_list(ui),
                12=>{
                    ui.heading("Edit environment");
                    edit(ui,&mut self.new_name,"Nama environment");
                    ui.label(r#"Variabel JSON, misalnya {"base":"https://example.org"}"#);
                    area(ui,&mut self.ws.env_json,"Objek JSON",(ctx.screen_rect().height()-320.).clamp(80.,220.));
                    ui.colored_label(colors().dim,"Variabel disimpan di perangkat tanpa enkripsi. Hindari menyimpan rahasia.");
                    if ui.add(primary("Simpan dan aktifkan")).clicked(){
                        let id=(!self.item_id.is_empty()).then_some(self.item_id.as_str());
                        let result=self.lib.save_env(id,&self.new_name,&self.ws.env_json);
                        self.finish(result,0);
                    }
                }
                13=>{
                    ui.heading("Hapus environment?");
                    ui.label(&self.new_name);
                    if ui.button(RichText::new("Hapus").color(colors().fail)).clicked(){
                        let result=self.lib.delete_env(&self.item_id);self.finish(result,11);
                    }
                }
                14=>self.history_list(ui),
                15=>{
                    ui.heading("Hapus seluruh riwayat?");
                    ui.label("Koleksi dan tab tetap tersimpan.");
                    if ui.button(RichText::new("Hapus riwayat").color(colors().fail)).clicked(){
                        let result=rustman_store::clear_history(&self.lib.db);
                        if result.is_ok(){self.ws.history.clear();}
                        self.finish(result,14);
                    }
                }
                16=>{
                    ui.heading("Hapus koleksi?");
                    let count=self.lib.requests.iter().filter(|r|r.collection_id==self.item_id).count();
                    ui.label(format!("Koleksi “{}”, semua folder dan {count} permintaan akan dihapus permanen. Tab terkait akan ditutup, termasuk perubahan yang belum disimpan. Riwayat tetap ada.",self.new_name));
                    if ui.button(RichText::new("Hapus koleksi permanen").color(colors().fail)).clicked(){
                        if self.tabs.iter().any(|d|d.req.collection_id==self.item_id && d.pending.is_some()){self.name_error="Tunggu pengiriman selesai.".into();}
                        else{
                            let result=self.lib.delete_collection(&self.item_id);
                            if result.is_ok(){
                                let current=self.tabs[self.active].req.id.clone();
                                self.tabs.retain(|t|t.req.collection_id!=self.item_id);
                                if self.tabs.is_empty(){self.tabs.push(self.blank())}
                                self.active=self.tabs.iter().position(|d|d.req.id==current).unwrap_or(0);
                                self.search.clear();self.msg="Koleksi dihapus".into();
                            }
                            self.finish(result,self.previous);
                        }
                    }
                }
                17|18=>{
                    ui.heading(if which==17{"Buat folder"}else{"Ubah nama folder"});
                    edit(ui,&mut self.new_name,"Nama folder");
                    if ui.add(primary("Simpan")).clicked(){
                        let result=self.lib.folder(&self.ws.parent,&self.new_name,(which==18).then_some(self.item_id.as_str()));
                        if result.is_ok(){self.ws.folded.remove(&self.ws.parent);self.search.clear();}
                        self.finish(result,self.previous);
                    }
                }
                19=>{
                    ui.heading("Kelola folder");
                    ui.label(&self.new_name);
                    if ui.add(primary("+ Permintaan baru")).clicked(){self.start_placement(Mode::New)}
                    if ui.button("+ Subfolder").clicked(){self.ws.parent=self.item_id.clone();self.new_name.clear();self.dialog=17;}
                    if ui.button("Ubah nama").clicked(){self.dialog=18;}
                }
                _=>{}
            }
            if !self.name_error.is_empty(){ui.colored_label(colors().fail,&self.name_error);}
            if ui.button(if matches!(which,11|14){"Tutup"}else{"Batal"}).clicked(){
                self.dialog=match which{12|13=>11,15=>14,16..=19=>self.previous,_=>0};
                self.name_error.clear();
            }
        });
        if self.dialog != 12 {
            self.ws.env_json.clear();
        }
    }
}
