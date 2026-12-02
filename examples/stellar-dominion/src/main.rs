use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use moltke_core::{
    CommandAction, CountryId, CountryTag, EdgeId, FixedStepClock, MapEdge, MapGraph, MapNode,
    PlayerId, Position3, ProvinceId, QueuedCommand, Simulation, Tick,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

const PLAYER: CountryId = CountryId(1);
const TICKS_PER_MONTH: u64 = 10;

#[derive(Clone)]
struct StarSystem {
    id: u32,
    name: &'static str,
    x: i64,
    y: i64,
    energy: i64,
    minerals: i64,
    research: i64,
}

struct Game {
    sim: Simulation,
    clock: FixedStepClock,
    last_frame: Instant,
    systems: Vec<StarSystem>,
    resources: [i64; 3],
    month: u64,
    selected: u32,
    researched: BTreeSet<&'static str>,
    research_progress: i64,
    message: String,
    sequence: u64,
}

impl Game {
    fn new() -> Self {
        let systems = vec![
            StarSystem { id: 1, name: "Sol", x: 130, y: 180, energy: 2, minerals: 2, research: 1 },
            StarSystem { id: 2, name: "Kepler", x: 360, y: 100, energy: 3, minerals: 1, research: 2 },
            StarSystem { id: 3, name: "Vega", x: 570, y: 210, energy: 1, minerals: 4, research: 1 },
            StarSystem { id: 4, name: "Epsilon Eridani", x: 390, y: 390, energy: 2, minerals: 2, research: 3 },
            StarSystem { id: 5, name: "Sirius", x: 150, y: 440, energy: 4, minerals: 1, research: 1 },
            StarSystem { id: 6, name: "Tau Ceti", x: 700, y: 440, energy: 2, minerals: 3, research: 2 },
            StarSystem { id: 7, name: "未知-7", x: 770, y: 170, energy: 3, minerals: 3, research: 3 },
        ];
        let mut graph = MapGraph::default();
        for s in &systems {
            graph.add_node(MapNode {
                id: moltke_core::NodeId(s.id),
                key: s.name.to_owned(),
                position: Some(Position3 { x: s.x, y: s.y, z: 0 }),
                tags: BTreeSet::new(),
            }).expect("unique star system");
        }
        let lanes = [(1,1,2),(2,2,3),(3,2,4),(4,1,5),(5,4,5),(6,3,6),(7,3,7),(8,4,6)];
        for (id, from, to) in lanes {
            graph.add_edge(MapEdge { id: EdgeId(id), from: moltke_core::NodeId(from), to: moltke_core::NodeId(to), base_cost: 1, tags: BTreeSet::new() }).expect("unique hyperlane");
            graph.add_edge(MapEdge { id: EdgeId(id + 100), from: moltke_core::NodeId(to), to: moltke_core::NodeId(from), base_cost: 1, tags: BTreeSet::new() }).expect("unique reverse hyperlane");
        }
        let mut sim = Simulation::new(0x51_7E_11_A2);
        *sim.state_mut().map_graph_mut() = graph;
        let commands = vec![
            QueuedCommand::new(Tick(1), PlayerId(0), 0, CommandAction::AddCountry { country_id: PLAYER, tag: CountryTag::new("HUM").expect("tag") }),
            QueuedCommand::new(Tick(1), PlayerId(0), 1, CommandAction::AddProvince { province_id: ProvinceId(1), owner: Some(PLAYER) }),
            QueuedCommand::new(Tick(1), PlayerId(0), 2, CommandAction::AddProvince { province_id: ProvinceId(2), owner: None }),
            QueuedCommand::new(Tick(1), PlayerId(0), 3, CommandAction::AddProvince { province_id: ProvinceId(3), owner: None }),
            QueuedCommand::new(Tick(1), PlayerId(0), 4, CommandAction::AddProvince { province_id: ProvinceId(4), owner: None }),
            QueuedCommand::new(Tick(1), PlayerId(0), 5, CommandAction::AddProvince { province_id: ProvinceId(5), owner: None }),
            QueuedCommand::new(Tick(1), PlayerId(0), 6, CommandAction::AddProvince { province_id: ProvinceId(6), owner: None }),
            QueuedCommand::new(Tick(1), PlayerId(0), 7, CommandAction::AddProvince { province_id: ProvinceId(7), owner: None }),
        ];
        sim.schedule_commands(commands).expect("initial setup");
        sim.step().expect("initial tick");
        Self {
            sim, clock: FixedStepClock::new(2).expect("positive speed"), last_frame: Instant::now(),
            systems, resources: [30, 30, 0], month: 1, selected: 1,
            researched: BTreeSet::new(), research_progress: 0,
            message: "Welcome, Commander. Explore the nearby stars and build your first colony.".into(),
            sequence: 8,
        }
    }

    fn owner(&self, id: u32) -> bool {
        self.sim.state().provinces().get(&ProvinceId(id)).and_then(|p| p.owner) == Some(PLAYER)
    }

    fn queue(&mut self, action: CommandAction) -> bool {
        let tick = Tick(self.sim.state().tick().0 + 1);
        let cmd = QueuedCommand::new(tick, PlayerId(0), self.sequence, action);
        match self.sim.schedule_command(cmd) {
            Ok(()) => { self.sequence += 1; true }
            Err(e) => { self.message = format!("Command rejected: {e:?}"); false }
        }
    }

    fn colonize(&mut self) {
        let id = self.selected;
        if self.owner(id) { self.message = "This system is already part of your empire.".into(); return; }
        let connected = self.systems.iter().any(|s| self.owner(s.id) && self.adjacent(s.id, id));
        if !connected { self.message = "No explored hyperlane connection to this system.".into(); return; }
        if self.resources[1] < 15 || self.resources[0] < 10 {
            self.message = "Colonization requires 10 energy and 15 minerals.".into(); return;
        }
        if self.queue(CommandAction::TransferProvince { province_id: ProvinceId(id), new_owner: Some(PLAYER) }) {
            self.resources[0] -= 10;
            self.resources[1] -= 15;
            self.message = format!("Colony ship dispatched to {}. System secured.", self.systems[(id-1) as usize].name);
        }
    }

    fn adjacent(&self, a: u32, b: u32) -> bool {
        let pairs = [(1,2),(2,3),(2,4),(1,5),(4,5),(3,6),(3,7),(4,6)];
        pairs.iter().any(|&(x,y)| (x==a && y==b) || (x==b && y==a))
    }

    fn advance(&mut self) {
        if let Err(e) = self.sim.step() { self.message = format!("Simulation error: {e:?}"); return; }
        if self.sim.state().tick().0 % TICKS_PER_MONTH == 0 {
            self.month += 1;
            let mut income = [0; 3];
            for s in &self.systems {
                if self.owner(s.id) { income[0] += s.energy; income[1] += s.minerals; income[2] += s.research; }
            }
            for i in 0..3 { self.resources[i] += income[i]; }
            self.research_progress += income[2];
            if self.research_progress >= 30 && !self.researched.contains("Advanced Alloys") {
                self.research_progress -= 30;
                self.researched.insert("Advanced Alloys");
                self.message = "Research completed: Advanced Alloys. Fleet construction is now more efficient.".into();
            }
        }
    }
}

impl eframe::App for Game {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_frame);
        self.last_frame = now;
        let _ = self.clock.accumulate(elapsed);
        let due = if self.clock.is_paused() { 0 } else { self.clock.take_due_ticks(8) };
        for _ in 0..due { self.advance(); }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("STELLAR DOMINION");
                ui.separator();
                ui.label(format!("Year 2200 + {}", self.month / 12));
                ui.separator();
                ui.label(format!("Energy ⚡ {}", self.resources[0]));
                ui.label(format!("Minerals ◆ {}", self.resources[1]));
                ui.label(format!("Research ◈ {}", self.resources[2]));
                ui.separator();
                let mut paused = self.clock.is_paused();
                if ui.checkbox(&mut paused, "Pause").changed() { self.clock.set_paused(paused); }
                if ui.button("▶ Tick").clicked() { self.advance(); }
                let mut speed = self.clock.tick_rate_hz();
                if ui.add(egui::Slider::new(&mut speed, 1..=10).text("Speed")).changed() {
                    let paused = self.clock.is_paused();
                    self.clock = FixedStepClock::new(speed).expect("positive speed");
                    self.clock.set_paused(paused);
                }
            });
        });

        egui::SidePanel::left("systems").default_width(210.0).show(ctx, |ui| {
            ui.heading("GALACTIC DIRECTORY");
            for s in &self.systems {
                let label = if self.owner(s.id) { format!("● {}", s.name) } else { format!("○ {}", s.name) };
                if ui.selectable_label(self.selected == s.id, label).clicked() { self.selected = s.id; }
            }
            ui.separator();
            ui.heading("RESEARCH");
            if self.researched.contains("Advanced Alloys") {
                ui.label("✓ Advanced Alloys");
            } else {
                ui.label("Advanced Alloys");
                ui.add(egui::ProgressBar::new((self.research_progress as f32 / 30.0).clamp(0.0,1.0)).text(format!("{}/30", self.research_progress)));
            }
        });

        egui::SidePanel::right("details").default_width(230.0).show(ctx, |ui| {
            let s = self.systems[(self.selected - 1) as usize].clone();
            ui.heading("SYSTEM INTEL");
            ui.label(egui::RichText::new(s.name).size(22.0).strong());
            ui.label(if self.owner(s.id) { "Controlled by: Humanity" } else { "Unclaimed frontier" });
            ui.separator();
            ui.label(format!("Energy output: +{}", s.energy));
            ui.label(format!("Mineral output: +{}", s.minerals));
            ui.label(format!("Science output: +{}", s.research));
            ui.separator();
            if !self.owner(s.id) && ui.button("Establish colony (10⚡ 15◆)").clicked() { self.colonize(); }
            if self.owner(s.id) { ui.label("Colony established"); }
            ui.separator();
            ui.label("Empire overview");
            ui.label(format!("Systems: {}", self.systems.iter().filter(|x| self.owner(x.id)).count()));
            ui.label(format!("Simulation tick: {}", self.sim.state().tick().0));
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("THE FRONTIER");
            let (rect, _) = ui.allocate_exact_size(ui.available_size().max(Vec2::splat(240.0)), Sense::hover());
            ui.painter().rect_filled(rect, 5.0, Color32::from_rgb(7, 13, 29));
            let pos = |s: &StarSystem| Pos2::new(rect.left()+s.x as f32/900.0*rect.width(), rect.top()+s.y as f32/550.0*rect.height());
            let lanes = [(1,2),(2,3),(2,4),(1,5),(4,5),(3,6),(3,7),(4,6)];
            for (a,b) in lanes {
                let p = pos(&self.systems[(a-1) as usize]);
                let q = pos(&self.systems[(b-1) as usize]);
                ui.painter().line_segment([p,q], Stroke::new(1.5, Color32::from_rgb(70,91,120)));
            }
            for s in &self.systems {
                let p = pos(s);
                let owned = self.owner(s.id);
                let color = if owned { Color32::from_rgb(65,180,255) } else { Color32::from_rgb(170,180,200) };
                ui.painter().circle_filled(p, if self.selected==s.id { 10.0 } else { 7.0 }, color);
                ui.painter().circle_stroke(p, 13.0, Stroke::new(if self.selected==s.id {2.5} else {1.0}, if self.selected==s.id {Color32::YELLOW} else {Color32::WHITE}));
                ui.painter().text(p+Vec2::new(0.0,15.0), Align2::CENTER_TOP, s.name, egui::FontId::proportional(12.0), Color32::WHITE);
                let hit = Rect::from_center_size(p, Vec2::splat(28.0));
                if ui.interact(hit, ui.make_persistent_id(("star",s.id)), Sense::click()).clicked() { self.selected=s.id; }
            }
        });

        egui::TopBottomPanel::bottom("message").show(ctx, |ui| { ui.label(&self.message); });
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn main() -> eframe::Result<()> {
    eframe::run_native("Stellar Dominion — Moltke v1", eframe::NativeOptions::default(), Box::new(|_| Ok(Box::new(Game::new()))))
}
