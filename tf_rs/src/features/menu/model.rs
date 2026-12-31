//! The menu described as data: tabs hold sub-tabs, sub-tabs hold blocks of card columns, cards
//! hold rows. The normal view and search both draw from it.

use std::borrow::Cow;

use nuklear::{Color, Icon, Nuklear, Rect};

use super::Ui;
use crate::{
    config::{ChamsGroupConfig, ChamsTargetConfig, Config},
    features::binds::Bind,
};

/// Reaches a setting inside the config
pub type Get<T> = fn(&mut Config) -> &mut T;
/// Reads whether something is on
pub type Test = fn(&Config) -> bool;

/// `|c| &mut c.<path>` as a `Get`
macro_rules! get {
    ($($path:tt)+) => {
        (|c: &mut $crate::config::Config| &mut c.$($path)+) as $crate::features::menu::model::Get<_>
    };
}
/// `|c| c.<path>` as a `Test`
macro_rules! test {
    ($($path:tt)+) => {
        (|c: &$crate::config::Config| c.$($path)+) as $crate::features::menu::model::Test
    };
}
pub(super) use {get, test};

#[derive(Clone, Copy)]
pub enum Label {
    Static(&'static str),
    /// Changes with the config or the player database, e.g. category names
    Dyn(fn(&Config) -> String),
}

impl Label {
    pub fn text(&self, config: &Config) -> Cow<'static, str> {
        match self {
            Label::Static(s) => Cow::Borrowed(s),
            Label::Dyn(f) => Cow::Owned(f(config)),
        }
    }
}

#[derive(Clone)]
pub struct MultiItem {
    pub label: Label,
    pub on: Get<bool>,
    pub color: Option<Get<Color>>,
    /// While this is on, team colors are used instead of `color`
    pub team: Option<Test>,
}

/// Dropdown of checkboxes
pub struct Multi {
    /// Title of its popup
    pub title: Label,
    pub items: Vec<MultiItem>,
    /// Runs after one of them was switched
    pub changed: Option<fn(&mut Config)>,
}

pub enum Options {
    Static(&'static [&'static str]),
    Dyn(fn() -> Vec<String>),
}

impl Options {
    pub fn list(&self) -> Vec<Cow<'static, str>> {
        match self {
            Options::Static(s) => s.iter().map(|s| Cow::Borrowed(*s)).collect(),
            Options::Dyn(f) => f().into_iter().map(Cow::Owned).collect(),
        }
    }
}

/// Upper end of a slider
pub enum Max {
    Fixed(i32),
    /// Follows another setting, e.g. the far field of view can't pass the close one
    Dyn(fn(&Config) -> i32),
}

pub enum Kind {
    /// Checkbox, optionally with a color
    Toggle {
        on: Get<bool>,
        color: Option<Get<Color>>,
    },
    /// Checkbox for whether the bind is used, and its key
    Bind(Bind),
    Slider {
        value: Get<i32>,
        min: i32,
        max: Max,
        step: i32,
        unit: &'static str,
    },
    Select {
        value: Get<usize>,
        options: Options,
        /// Runs after the choice changed
        changed: Option<fn(&mut Config)>,
    },
    /// A color without a checkbox
    Swatch {
        color: Get<Color>,
    },
    Multi(Multi),
    /// Column headers over rows of two multi-check dropdowns
    Grid {
        cols: [&'static str; 2],
        rows: Vec<(&'static str, [Multi; 2])>,
    },
    /// Material, colors of its passes and overlays
    Chams {
        group: Get<ChamsGroupConfig>,
        /// Viewmodels are never behind anything, so only the visible pass applies
        first_person: bool,
    },
    /// Colors the aimbot target is drawn in
    ChamsTarget {
        target: Get<ChamsTargetConfig>,
    },
    /// Text that can't be changed
    Info(fn() -> String),
    /// Drawn by its own code
    Custom(Custom),
}

pub struct Custom {
    /// Height for a card body `avail` tall at most
    pub height: fn(&Config, f32) -> f32,
    pub draw: fn(&Nuklear, &mut Config, Rect, &mut Ui),
}

pub struct Row {
    /// What search matches, and the label shown for most kinds
    pub label: Label,
    pub kind: Kind,
    /// Indented, and dimmed and locked while this is off
    pub dep: Option<Test>,
    /// Left out of its card while this is off
    pub show: Option<Test>,
}

pub struct Card {
    pub title: &'static str,
    /// The card's own checkbox, in its header
    pub master: Option<Get<bool>>,
    /// Other switches the card needs on
    pub gates: Vec<Test>,
    /// Shows a refresh button in the header that runs this
    pub refresh: Option<fn()>,
    pub rows: Vec<Row>,
}

/// One full width column, or two side by side
pub struct Block {
    pub cols: Vec<Vec<Card>>,
}

pub struct Sub {
    pub label: &'static str,
    /// The checkbox on the right of the sub-tab bar
    pub master: Option<Get<bool>>,
    pub blocks: Vec<Block>,
    /// Width of the first of two columns relative to the second
    pub ratio: f32,
    /// Shows the model preview beside the menu while `master` is on
    pub preview: bool,
}

pub struct Tab {
    pub label: &'static str,
    pub icon: Icon,
    pub subs: Vec<Sub>,
}

pub fn toggle(label: &'static str, on: Get<bool>) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Toggle { on, color: None },
        dep: None,
        show: None,
    }
}

pub fn toggle_color(label: &'static str, on: Get<bool>, color: Get<Color>) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Toggle {
            on,
            color: Some(color),
        },
        dep: None,
        show: None,
    }
}

pub fn bind(label: &'static str, bind: Bind) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Bind(bind),
        dep: None,
        show: None,
    }
}

pub fn slider(
    label: &'static str,
    value: Get<i32>,
    min: i32,
    max: i32,
    step: i32,
    unit: &'static str,
) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Slider {
            value,
            min,
            max: Max::Fixed(max),
            step,
            unit,
        },
        dep: None,
        show: None,
    }
}

pub fn select(label: &'static str, value: Get<usize>, options: &'static [&'static str]) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Select {
            value,
            options: Options::Static(options),
            changed: None,
        },
        dep: None,
        show: None,
    }
}

pub fn swatch(label: &'static str, color: Get<Color>) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Swatch { color },
        dep: None,
        show: None,
    }
}

pub fn chams(label: &'static str, group: Get<ChamsGroupConfig>) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Chams {
            group,
            first_person: false,
        },
        dep: None,
        show: None,
    }
}

pub fn info(label: &'static str, value: fn() -> String) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Info(value),
        dep: None,
        show: None,
    }
}

pub fn custom(
    label: &'static str,
    height: fn(&Config, f32) -> f32,
    draw: fn(&Nuklear, &mut Config, Rect, &mut Ui),
) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Custom(Custom { height, draw }),
        dep: None,
        show: None,
    }
}

pub fn item(label: &'static str, on: Get<bool>) -> MultiItem {
    MultiItem {
        label: Label::Static(label),
        on,
        color: None,
        team: None,
    }
}

pub fn item_color(label: &'static str, on: Get<bool>, color: Get<Color>) -> MultiItem {
    MultiItem {
        label: Label::Static(label),
        on,
        color: Some(color),
        team: None,
    }
}

pub fn multi(label: &'static str, items: Vec<MultiItem>) -> Row {
    Row {
        label: Label::Static(label),
        kind: Kind::Multi(Multi {
            title: Label::Static(label),
            items,
            changed: None,
        }),
        dep: None,
        show: None,
    }
}

impl MultiItem {
    pub fn label_dyn(self, label: fn(&Config) -> String) -> MultiItem {
        MultiItem {
            label: Label::Dyn(label),
            ..self
        }
    }
}

impl Row {
    /// Indent the row and lock it while `dep` is off
    pub fn dep(self, dep: Test) -> Row {
        Row {
            dep: Some(dep),
            ..self
        }
    }

    /// Leave the row out of its card while `show` is off
    pub fn show(self, show: Test) -> Row {
        Row {
            show: Some(show),
            ..self
        }
    }

    pub fn label_dyn(self, label: fn(&Config) -> String) -> Row {
        Row {
            label: Label::Dyn(label),
            ..self
        }
    }

    /// Slider whose top end follows another setting
    pub fn max_dyn(mut self, f: fn(&Config) -> i32) -> Row {
        if let Kind::Slider { max, .. } = &mut self.kind {
            *max = Max::Dyn(f);
        }
        self
    }

    /// Select whose options change at runtime
    pub fn options_dyn(mut self, f: fn() -> Vec<String>) -> Row {
        if let Kind::Select { options, .. } = &mut self.kind {
            *options = Options::Dyn(f);
        }
        self
    }

    /// Select or multi-check dropdown that runs `f` after its choice changed
    pub fn on_change(mut self, f: fn(&mut Config)) -> Row {
        match &mut self.kind {
            Kind::Select { changed, .. } | Kind::Multi(Multi { changed, .. }) => *changed = Some(f),
            _ => {}
        }
        self
    }

    /// Chams row for a viewmodel, which has no occluded pass
    pub fn first_person(mut self) -> Row {
        if let Kind::Chams { first_person, .. } = &mut self.kind {
            *first_person = true;
        }
        self
    }
}

impl Card {
    pub fn new(title: &'static str, rows: Vec<Row>) -> Card {
        Card {
            title,
            master: None,
            gates: Vec::new(),
            refresh: None,
            rows,
        }
    }

    pub fn master(self, master: Get<bool>) -> Card {
        Card {
            master: Some(master),
            ..self
        }
    }

    pub fn gate(mut self, gate: Test) -> Card {
        self.gates.push(gate);
        self
    }

    pub fn refresh(self, f: fn()) -> Card {
        Card {
            refresh: Some(f),
            ..self
        }
    }
}

impl Block {
    pub fn one(cards: Vec<Card>) -> Block {
        Block { cols: vec![cards] }
    }

    pub fn two(left: Vec<Card>, right: Vec<Card>) -> Block {
        Block {
            cols: vec![left, right],
        }
    }
}

impl Sub {
    pub fn new(label: &'static str, blocks: Vec<Block>) -> Sub {
        Sub {
            label,
            master: None,
            blocks,
            ratio: 1.0,
            preview: false,
        }
    }

    pub fn master(self, master: Get<bool>) -> Sub {
        Sub {
            master: Some(master),
            ..self
        }
    }

    pub fn ratio(self, ratio: f32) -> Sub {
        Sub { ratio, ..self }
    }

    pub fn preview(self) -> Sub {
        Sub {
            preview: true,
            ..self
        }
    }
}
