//! ARC's E3 mark from the Nothing Software brand pack.

use rune::{Color, Direction, El, Icon, TextStyle, icon, row, text};

use crate::palette::Pal;

pub const APP_NAME: &str = "ARC";
pub const PROJECT_URL: &str = "https://github.com/Nothing-Software/NothingARC";

impl Pal {
    /// Account selection and usage indicators use ARC's warm accent in the default dark theme.
    pub fn account_usage_accent(&self) -> Color {
        if self.dark && self.theme == 0 && !self.forced {
            rune::color::hex("#efbb86").unwrap_or(self.accent)
        } else {
            self.accent
        }
    }
}

static PRIMARY: Icon = Icon {
    name: "arc-primary",
    view: 100.0,
    body: include_str!("../assets/arc-primary.svg.body"),
};
static INVERSE: Icon = Icon {
    name: "arc-inverse",
    view: 100.0,
    body: include_str!("../assets/arc-inverse.svg.body"),
};

pub fn lockup(p: &Pal, size: f32) -> El {
    let mark = if p.dark { &PRIMARY } else { &INVERSE };
    row().dir(Direction::Ltr).center_y().gap(size * 0.25)
        .role("img").label_static(APP_NAME)
        .child(icon(mark, size).a11y_hidden())
        .child(text(APP_NAME).font(TextStyle::new(size * 0.68, 650.0)).color(p.text).a11y_hidden())
}
