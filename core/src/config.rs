use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge { Left, Right, Top, Bottom }

impl Edge {
    pub fn vertical(self) -> bool { matches!(self, Edge::Left | Edge::Right) }
    pub fn index(self) -> usize { self as usize }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner { Tl, Tr, Bl, Br }

/// Somewhere a double tap can have a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot { Corner(Corner), Edge(Edge) }

/// What an edge does when a finger slides along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    None,
    // Levels, 0 to 1
    Volume, Brightness, Keylight, Mic,
    /// Night Shift: 0 is off.
    Warmth,
    /// Darker than the screen's own brightness goes. 1 leaves the picture alone.
    Dim,
    // Focus timer, in minutes
    Timer,
    // Continuous, no level to show
    Scroll,
    // One action per notch of travel
    Tabs, Undo, Zoom, Spaces, Seek, Apps, Windows, History,
    /// Walks through the speakers and headphones that are connected.
    Output,
    /// Walks the front window through [`SLOTS`].
    Window,
    // One action per slide
    Track,
}

impl Control {
    pub fn is_level(self) -> bool {
        matches!(self, Control::Volume | Control::Brightness | Control::Keylight | Control::Mic | Control::Warmth | Control::Dim)
    }
    /// Travel per notch, as a share of the whole edge at 1x speed. None means continuous.
    pub fn notch(self) -> Option<f32> {
        match self {
            Control::Tabs => Some(0.09),
            Control::Undo => Some(0.07),
            Control::Zoom => Some(0.09),
            Control::Spaces => Some(0.26),
            Control::Seek => Some(0.06),
            Control::Apps => Some(0.1),
            Control::Windows => Some(0.16),
            Control::Output => Some(0.2),
            Control::History => Some(0.24),
            Control::Window => Some(0.1),
            Control::Track => Some(0.16),
            _ => None,
        }
    }
}

/// Where a window can go, left to right: start and width as shares of the screen.
pub const SLOTS: [(f64, f64); 7] = [
    (0.0, 1.0 / 3.0), (0.0, 0.5), (0.0, 2.0 / 3.0), (0.0, 1.0), (1.0 / 3.0, 2.0 / 3.0), (0.5, 0.5), (2.0 / 3.0, 1.0 / 3.0),
];
pub const FULL: usize = 3;

/// The slot a window is already in, or the full one if it is somewhere of its own.
pub fn slot_of(x: f64, w: f64, h: f64) -> usize {
    let near = |i: &usize| (SLOTS[*i].0 - x).abs() < 0.03 && (SLOTS[*i].1 - w).abs() < 0.03;
    if h > 0.94 { (0..SLOTS.len()).find(near).unwrap_or(FULL) } else { FULL }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    /// Bundle identifier. Empty for the layer that applies everywhere.
    pub app: String,
    pub name: String,
    /// Left, right, top, bottom.
    pub edges: [Control; 4],
}

impl Default for Layer {
    fn default() -> Self {
        Layer {
            app: String::new(),
            name: "Everywhere".into(),
            edges: [Control::Brightness, Control::Volume, Control::Timer, Control::Track],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub volume: Option<f32>,
    pub brightness: Option<f32>,
    pub keylight: Option<f32>,
    #[serde(default)]
    pub warmth: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Which new defaults these settings have already been offered. Missing means none.
    #[serde(default)]
    pub offered: u8,
    pub on: bool,
    /// The first layer applies everywhere; the rest belong to one app each.
    pub layers: Vec<Layer>,
    /// Double-tap action for each corner: tl, tr, bl, br.
    pub corners: [String; 4],
    /// And for each edge: left, right, top, bottom.
    pub edge_taps: [String; 4],
    /// Which corner opens the fan when held.
    pub fan_corner: Option<Corner>,
    pub fan: Vec<String>,
    pub scenes: Vec<Scene>,
    /// 0 off, 1 light, 2 medium, 3 strong
    pub haptics: u8,
    /// Share of the edge's travel for a full sweep is 1 / speed.
    pub speed: f32,
    /// Strip width as a share of the trackpad's height.
    pub width: f32,
    /// How much of the left and right edges can start a slide, from the bottom up.
    pub area: f32,
    /// "", "fn" or "alt"
    pub require: String,
    pub precise: bool,
    pub hold_pointer: bool,
    pub hud: bool,
    /// Scrolling keeps going after a flick.
    pub glide: bool,
    /// Slide along the sides of a Magic Mouse too.
    pub mouse: bool,
    /// Fill the sliders with the Mac's accent colour.
    pub accent: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            offered: 2,
            on: true,
            layers: vec![Layer::default()],
            corners: ["none", "mute", "copy", "paste"].map(String::from),
            edge_taps: ["none"; 4].map(String::from),
            fan_corner: Some(Corner::Tl),
            fan: ["play", "snapback", "awake", "dark", "lock"].map(String::from).to_vec(),
            scenes: vec![
                Scene { name: "Day".into(), volume: Some(0.5), brightness: Some(0.9), keylight: Some(0.0), warmth: Some(0.0) },
                Scene { name: "Night".into(), volume: Some(0.2), brightness: Some(0.25), keylight: Some(0.3), warmth: Some(0.6) },
            ],
            haptics: 2,
            speed: 1.5,
            width: 0.09,
            area: 1.0,
            require: String::new(),
            precise: false,
            hold_pointer: true,
            hud: true,
            glide: true,
            mouse: false,
            accent: false,
        }
    }
}

impl Config {
    /// Pull hand-edited or older files back into range instead of refusing them.
    pub fn sane(mut self) -> Self {
        let clamp = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        // Copy and paste arrived later. Each goes to its bottom corner if that is free, or else to the edge on that
        // side. Only once, so taking them out again lasts.
        if self.offered < 2 {
            for (i, id) in [(0, "copy"), (1, "paste")] {
                if self.corners.iter().chain(&self.edge_taps).any(|a| a == id) { continue; }
                let free = if self.corners[i + 2] == "none" && self.offered < 1 { &mut self.corners[i + 2] } else { &mut self.edge_taps[i] };
                if free == "none" { *free = id.into(); }
            }
            self.offered = 2;
        }
        self.speed = clamp(self.speed, 0.5, 4.0, 1.5);
        self.width = clamp(self.width, 0.04, 0.2, 0.09);
        self.area = clamp(self.area, 0.25, 1.0, 1.0);
        self.haptics = self.haptics.min(3);
        if self.layers.is_empty() { self.layers.push(Layer::default()); }
        self.layers[0].app.clear();
        self.fan.truncate(6);
        if self.fan.len() < 2 { self.fan = Config::default().fan; }
        for s in &mut self.scenes {
            for v in [&mut s.volume, &mut s.brightness, &mut s.keylight, &mut s.warmth] {
                *v = v.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0));
            }
        }
        self
    }

    /// What a double tap there does.
    pub fn tap(&self, spot: Spot) -> &str {
        match spot { Spot::Corner(c) => &self.corners[c as usize], Spot::Edge(e) => &self.edge_taps[e.index()] }
    }

    pub fn layer_for(&self, app: &str) -> usize {
        self.layers.iter().skip(1).position(|l| !l.app.is_empty() && l.app == app).map_or(0, |i| i + 1)
    }
}
