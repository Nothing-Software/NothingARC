//! Effort & speed tuning bar and speed submenu for the preset menu
//! (`packages/app/src/providers/models/preset-menu.tsx`, `opencode#69456`).

use opencode_kit::model::effort_label;
use opencode_ui::palette::{Elevate as _, Pal};
use rune::{
    Align, Color, El, Side, Spring, TextStyle, Transition, Tx, col, icon, row, spacer, text,
};
use rune_theme_opencode::icons as ic;

use super::actions::{flip_speed, open_speeds, set_effort, set_speed};
use super::state::{Row, row_offer};
use super::view::{
    HEADING, ROW_TEXT, SMALL, SMALL_MED, alt_label, offer_tag, speed_icon,
};
use super::{
    Speed, bolts_of, effort_scale, format_factor, ordered_speeds, short_effort_label,
    speed_description, speed_name,
};
use crate::{PickerHost, Pickers};

const SPEED_MENU_W: f32 = 320.0;
const COMPACT_W: f32 = 194.0;
const SPEED_GAP: f32 = 7.0;
const MARGIN: f32 = 8.0;
/// A level's side padding, in letters of its name, when the levels share their track by length.
const LEVEL_PAD_CHARS: f32 = 3.0;
const FOOTNOTE: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);

#[inline(never)]
fn level_button_face(p: &Pal, level: &str, on: bool, crowded: bool) -> El {
    let label = short_effort_label(level, crowded);
    let tip = effort_label(level);
    let key_name = format!("preset-level-{level}");
    let btn = row()
        .key(key_name)
        .role("button")
        .label(tip.clone())
        .help(tip)
        .help_above()
        .checked(on)
        .tab_index(-1)
        .preserve_focus_on_press(true)
        // Desktop's levels are `flex: 1 1 auto`: "a longer name takes the room a shorter one
        // doesn't need" (`preset-menu.css`). Rune's grow has no content basis, so each level
        // takes a share by the length of its name; equal shares cut "Medium" short beside a
        // speed chip while "Low" and "Max" had room to spare.
        .grow(label.chars().count() as f32 + LEVEL_PAD_CHARS)
        .min_w(0.0)
        .h(24.0)
        .px(4.0)
        .radius(4.0)
        .center()
        .fill(if on { p.layer2 } else { Color::TRANSPARENT })
        .child(
            text(label)
                .font(if on { SMALL_MED } else { SMALL })
                .color(if on { p.text } else { p.muted })
                .truncate_fade()
                .shrink()
                .min_w(0.0),
        );
    if !on { btn.hover(p.hover) } else { btn }
}

#[inline(never)]
fn tune_bar_frame(p: &Pal, buttons: Vec<El>, speed: Option<El>) -> El {
    let has_levels = !buttons.is_empty();
    let mut level_track = row()
        .key("model-presets-levels")
        .role("group")
        .label_static(opencode_i18n::t!("model.presets.effort"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .padding(2.0);
    for btn in buttons {
        level_track = level_track.child(btn);
    }
    col()
        .key("model-presets-tune-wrap")
        .w_full()
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .key("model-presets-tune")
                .w_full()
                .padding(8.0)
                .gap(6.0)
                .center_y()
                .child(if has_levels { level_track } else { spacer() })
                .children(speed),
        )
}

pub(super) fn tune_bar<S: PickerHost>(s: &S, p: &Pal, row_item: &Row<'_>, offered: &[Speed], menu_w: f32) -> El {
    let levels = effort_scale(row_item.model.effort_levels());
    if row_item.model.provider() == "openai" && s.pickers().access.is_some() {
        return codex_controls(s, p, row_item, offered, levels);
    }
    let crowded = levels.len() > 6 || (menu_w < 350.0 && levels.len() > 4);
    let mut buttons = Vec::with_capacity(levels.len());
    for level in levels {
        let on = row_item.preset.variant.as_deref() == Some(level.as_str());
        let face = level_button_face(p, &level, on, crowded);
        buttons.push(face.on_press(move |s: &mut S, tx: &mut Tx| {
            tx.instant();
            set_effort(s, level.clone(), true);
        }));
    }
    tune_bar_frame(
        p,
        buttons,
        speed_button::<S>(s, p, row_item.preset.speed.as_deref(), offered, false),
    )
}

fn codex_controls<S: PickerHost>(s: &S, p: &Pal, item: &Row<'_>, offered: &[Speed], levels: Vec<String>) -> El {
    let selected = item.model.resolve_effort(item.preset.variant.as_deref());
    let current = item.preset.speed.as_deref();
    let ultra = offered.iter().any(|speed| speed.id == "ultrafast");
    let mut header = row().w_full().center_y().gap(6.0);
    if ultra {
        let on = current == Some("ultrafast");
        let mut tip = speed_description(Some("ultrafast"), offered).to_owned();
        if let Some(key) = s.pickers().speed_model_key(&item.model.key, Some("ultrafast"))
            && let Some(owner) = s.pickers().model_owner(&key)
        {
            tip.push_str(" · ");
            tip.push_str(owner);
        }
        header = header.child(
            row().key("model-presets-ultrafast").role("button").label_static("Ultrafast")
                .checked(on).help(tip).help_above().preserve_focus_on_press(true)
                .h(28.0).px(7.0).gap(4.0).center().radius(6.0)
                .fill(if on { p.layer2 } else { Color::TRANSPARENT }).hover(p.hover)
                .box_shadow(Pal::ring_in(if on { p.accent } else { p.border }))
                .child(speed_icon(p, 2))
                .child(text("Ultrafast").font(SMALL_MED).color(if on { p.accent } else { p.text }))
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    tx.instant();
                    set_speed(s, (!on).then(|| "ultrafast".to_owned()), true);
                }),
        );
    }
    let mut title = col().grow(1.0).min_w(0.0).center();
    if let Some(level) = selected {
        title = title.child(text(effort_label(level)).font(SMALL_MED).color(p.accent));
    }
    header = header.child(title.child(text(item.model.name.to_string()).font(FOOTNOTE)
        .color(p.muted).truncate_fade().min_w(0.0)));
    if let Some(speed) = speed_button(s, p, current, offered, ultra) {
        header = header.child(speed);
    }
    if let Some(default) = item.model.resolve_effort(None) {
        let level = default.to_owned();
        let reset = opencode_i18n::t!("common.reset");
        header = header.child(row().key("model-presets-reset").role("button")
            .label_static(reset).help(format!("{reset} · {}", effort_label(default))).help_above()
            .size(26.0, 28.0).radius(5.0).center().hover(p.hover).preserve_focus_on_press(true)
            .child(icon(&ic::RESET, 14.0).color(p.icon_muted))
            .on_press(move |s: &mut S, tx: &mut Tx| {
                tx.instant();
                set_effort(s, level.clone(), true);
            }));
    }
    let mut panel = col().key("model-presets-tune").w_full().padding(8.0).gap(4.0).child(header);
    if levels.len() > 1 {
        let mut track = row().key("model-presets-levels").role("group")
            .label_static(opencode_i18n::t!("model.presets.effort")).w_full().radius(12.0).fill(p.layer2);
        let active = levels.iter().position(|v| Some(v.as_str()) == selected);
        let last = levels.len() - 1;
        for (i, level) in levels.into_iter().enumerate() {
            let on = active == Some(i);
            let size = if on { 14.0 } else { 6.0 };
            let rail = |edge: bool, filled: bool| rune::el().grow(1.0).h(3.0)
                .fill(if edge { Color::TRANSPARENT } else if filled { p.accent } else { p.border });
            let label = effort_label(&level);
            track = track.child(row().key(format!("preset-level-{level}")).role("button")
                .label(label.clone()).help(label).help_above().checked(on).preserve_focus_on_press(true)
                .grow(1.0).min_w(0.0).h(24.0).center_y().radius(12.0).hover(p.hover)
                .child(rail(i == 0, active.is_some_and(|n| i <= n)))
                .child(rune::el().size(size, size).radius(size / 2.0)
                    .fill(if active.is_some_and(|n| i <= n) { p.accent } else { p.icon_muted }))
                .child(rail(i == last, active.is_some_and(|n| i < n)))
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    tx.instant();
                    set_effort(s, level.clone(), true);
                }));
        }
        panel = panel.child(track);
    }
    col().key("model-presets-tune-wrap").w_full().child(rune::hairline(p.border_muted).w_full()).child(panel)
}

// Inline: a direct toggle and a price menu, including for one alternative.
// Both hit targets use the same actions as Option+F and Option+Shift+F.
fn speed_button<S: PickerHost>(
    s: &S,
    p: &Pal,
    current: Option<&str>,
    offered: &[Speed],
    dedicated_ultra: bool,
) -> Option<El> {
    if offered.is_empty() || (dedicated_ultra && offered.len() == 1) {
        return None;
    }
    let target = if dedicated_ultra {
        "fast".to_owned()
    } else {
        current.map(str::to_owned).or_else(|| super::toggle_speed(offered))?
    };
    let active = current == Some(target.as_str());
    let mut tip = speed_name(Some(&target));
    if let Some(factor) = speed_factor(Some(&target), offered) {
        tip.push_str(" · ");
        tip.push_str(&format_factor(factor));
    }
    let open = s.pickers().preset_menu.speed_menu.is_open();
    let button = || row().role("button").tab_index(-1).preserve_focus_on_press(true)
        .h(28.0).radius(5.0).center().hover(p.hover).help_above();
    let mark = speed_icon(p, bolts_of(&target, offered));
    let toggle = button()
        .key("model-presets-toggle-speed")
        .checked(active)
        .label(tip.clone())
        .help(if active { speed_name(None) } else { tip })
        .help_keys(vec![alt_label().to_owned(), "F".to_owned()])
        .hover_group()
        // Reserve the same space for the clock, one bolt and two bolts.
        .w(if dedicated_ultra { 52.0 } else { 32.0 })
        .gap(3.0)
        .child(if active { mark } else { mark.group_opacity(0.65, 1.0) })
        .children(dedicated_ultra.then(|| text("Fast").font(SMALL_MED).color(if active { p.accent } else { p.text })))
        .on_press(move |s: &mut S, tx: &mut Tx| {
            tx.instant();
            if dedicated_ultra {
                set_speed(s, (!active).then(|| "fast".to_owned()), true);
            } else {
                flip_speed(s, true);
            }
        });
    let title = opencode_i18n::t!("model.presets.speeds");
    let options = button()
        .key("model-presets-speed")
        .expanded(open)
        .label_static(title)
        .help(title)
        .help_keys(vec![alt_label().to_owned(), if cfg!(target_os = "macos") { "⇧" } else { "Shift" }.to_owned(), "F".to_owned()])
        .w(24.0)
        .child(icon(&ic::CHEVRON_DOWN, 14.0).color(p.icon_muted)
            .icon_rotation(if open { std::f32::consts::PI } else { 0.0 }).motion(Spring::NONE))
        .on_press(|s: &mut S, tx: &mut Tx| {
            tx.instant();
            open_speeds(s, !s.pickers().preset_menu.speed_menu.is_open());
        });
    Some(row()
        .center_y()
        .radius(6.0)
        .fill(if active { p.layer2 } else { Color::TRANSPARENT })
        .box_shadow(Pal::ring_in(p.border))
        .child(toggle)
        .child(rune::el().size(1.0, 16.0).fill(p.border))
        .child(options))
}

fn speed_factor(speed: Option<&str>, offered: &[Speed]) -> Option<f64> {
    match speed {
        None => Some(1.0),
        Some(id) => offered
            .iter()
            .find(|sp| sp.id == id)
            .and_then(|sp| sp.factor),
    }
}

pub(super) fn option_key(speed: Option<&str>) -> String {
    format!("speed-option-{}", speed.unwrap_or("standard"))
}

// The official overlay (packages/app/src/providers/models/preset-menu.css) covers the
// selected row. Keep it beside the whole picker whenever at least the compact list fits.
// Rune flips Right to Left and tracks the bottom edge as the picker moves.
fn speed_placement(menu_w: f32, win_w: f32, preferred: f32) -> (&'static str, Side, f32) {
    if let Some([x, _, w, _]) = rune::memo::window_layout("picker-presets-dismiss") {
        let [_, right, _, left] = opencode_ui::style::safe_area();
        // Match anchored_in: intersect the scrim with the safe viewport, then mirror
        // the preferred side just as Rune mirrors Side::Right in RTL.
        let min_x = x.max(left);
        let max_x = (x + w).min(win_w - right);
        let rtl = opencode_i18n::direction() == opencode_i18n::Direction::Rtl;
        let width = rune::memo::window_layout_with("model-presets", move |[px, _, pw, _]| {
            let right = max_x - px - pw - MARGIN - SPEED_GAP;
            let left = px - min_x - MARGIN - SPEED_GAP;
            let primary = if rtl { left } else { right };
            let room = if primary >= SPEED_MENU_W {
                primary
            } else {
                left.max(right)
            };
            if room >= SPEED_MENU_W {
                Some(preferred.min(room.floor()))
            } else {
                (room >= COMPACT_W).then_some(COMPACT_W)
            }
        });
        if let Some(width) = width.flatten() {
            return ("model-presets", Side::Right, width);
        }
    }
    (
        "model-presets-speed",
        Side::Top,
        preferred.min(menu_w - 2.0 * MARGIN),
    )
}

struct SpeedMenuLayout {
    anchor: &'static str,
    side: Side,
    width: f32,
    preferred: f32,
    compact: bool,
    pad: f32,
}

#[inline(never)]
fn speed_submenu_layout(offered: &[Speed], menu_w: f32, win_w: f32) -> SpeedMenuLayout {
    // Leave space for “Fastest” beside a dated promotion, within the parent menu.
    let preferred = if offered.iter().any(|sp| sp.promotion.is_some()) {
        SPEED_MENU_W + 32.0
    } else {
        SPEED_MENU_W
    };
    let (anchor, side, width) = speed_placement(menu_w, win_w, preferred);
    let compact = width < SPEED_MENU_W;
    let pad = if compact { 7.0 } else { 10.0 };
    SpeedMenuLayout {
        anchor,
        side,
        width,
        preferred,
        compact,
        pad,
    }
}

#[inline(never)]
fn speed_submenu_surface_face(p: &Pal, width: f32) -> El {
    col()
        .key("model-presets-speeds")
        .role("menu")
        .label_static(opencode_i18n::t!("model.presets.speeds"))
        .w(width)
        .padding(4.0)
        .radius(8.0)
        .fill(p.layer2)
        .elevate(p.floating)
        .transition(Transition::none())
        .motion(Spring::NONE)
        .preserve_focus_on_press(true)
}

#[inline(never)]
fn speed_option_face(
    p: &Pal,
    pk: &Pickers,
    row_item: &Row<'_>,
    offered: &[Speed],
    sp: Option<&str>,
    is_active: bool,
    layout: &SpeedMenuLayout,
) -> El {
    let checked = row_item.preset.speed.as_deref() == sp;
    let offer = sp.and_then(|id| row_offer(pk, row_item.model, Some(id)));
    let factor = speed_factor(sp, offered);
    let mut opt = row()
        .key(option_key(sp))
        .role("menuitemradio")
        .checked(checked)
        .w_full()
        .h(30.0)
        .px(layout.pad)
        .gap(if layout.compact { 6.0 } else { 8.0 })
        .center_y()
        .radius(5.0)
        .preserve_focus_on_press(true)
        .fill(if is_active {
            p.pressed
        } else {
            Color::TRANSPARENT
        })
        .child(
            row()
                .w(20.0)
                .center()
                .children(sp.map(|id| speed_icon(p, bolts_of(id, offered)))),
        )
        .child(
            text(speed_name(sp))
                .font(ROW_TEXT)
                .color(p.text)
                .truncate_fade()
                .shrink()
                .min_w(0.0),
        )
        .child(
            if layout.compact || (offer.is_some() && layout.width < layout.preferred) {
                spacer()
            } else {
                text(speed_description(sp, offered))
                    .font(ROW_TEXT)
                    .color(p.faint)
                    .truncate_fade()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
            },
        )
        .children(
            offer
                .as_ref()
                .filter(|_| !layout.compact)
                .map(|o| offer_tag(p, super::offer_label(o))),
        )
        .child(
            row()
                .min_w(28.0)
                .justify_end()
                .children(factor.map(|f| text(format_factor(f)).font(SMALL).color(p.muted))),
        )
        .child(
            row()
                .w(14.0)
                .center()
                .children(checked.then(|| icon(&ic::CHECK, 16.0).color(p.icon))),
        );
    if layout.compact
        && let Some(offer) = offer
    {
        opt = opt.help(super::offer_label(&offer));
    }
    if !is_active {
        opt = opt.hover(p.hover);
    }
    opt
}

#[inline(never)]
fn finish_speed_submenu(
    p: &Pal,
    model_name: &str,
    surface: El,
    options: Vec<El>,
    layout: &SpeedMenuLayout,
) -> El {
    let title = opencode_i18n::t!("model.presets.speeds.title", model = model_name);
    let mut list = col().w_full().child(
        row()
            .key("speed-menu-heading")
            .w_full()
            .h(24.0)
            .px(layout.pad)
            .pb(4.0)
            .items_end()
            .child(
                text(title)
                    .font(HEADING)
                    .color(p.faint)
                    .truncate_fade()
                    .shrink()
                    .min_w(0.0),
            ),
    );
    for opt in options {
        list = list.child(opt);
    }
    list = list
        .child(rune::hairline(p.border_muted).w_full().mt(4.0))
        .child(
            row().w_full().px(layout.pad).pt(6.0).pb(4.0).child(
                text(opencode_i18n::t!("model.presets.speeds.footnote"))
                    .font(if layout.compact {
                        TextStyle::new(10.0, 440.0).lh(14.0)
                    } else {
                        FOOTNOTE
                    })
                    .color(p.faint)
                    .shrink()
                    .wrap(),
            ),
        );
    let viewport = col().w_full().min_h(0.0).shrink();
    surface
        .child(opencode_ui::scroller::scroller("speed-options").hidden(viewport, list))
        .anchored_fit(layout.anchor, layout.side, Align::End, SPEED_GAP)
        .anchored_in("picker-presets-dismiss")
        .anchored_round()
}

pub(super) fn speed_submenu<S: PickerHost>(
    s: &S,
    p: &Pal,
    row_item: &Row<'_>,
    offered: &[Speed],
    active_idx: usize,
    menu_w: f32,
    win_w: f32,
) -> El {
    let pk = s.pickers();
    let layout = speed_submenu_layout(offered, menu_w, win_w);
    let surface = speed_submenu_surface_face(p, layout.width)
        .on_press(|_: &mut S| {})
        // Observe instead of adding another scrim: the same press can still choose a
        // different model, change effort or dismiss the picker. The bolt handles its own tap.
        .on_any_press(|_: &mut S, _, point, tx| {
            tx.live_only();
            if (0.0..point.w).contains(&point.x) && (0.0..point.h).contains(&point.y) {
                return;
            }
            tx.read_presented("model-presets-speed", move |s: &mut S, rect, tx| {
                if rect.is_some_and(|([x, y, w, h], _)| {
                    (x..x + w).contains(&point.window_x) && (y..y + h).contains(&point.window_y)
                }) {
                    tx.live_only();
                } else {
                    open_speeds(s, false);
                }
            });
        });

    let ordered = ordered_speeds(offered);
    let mut options = Vec::with_capacity(ordered.len());
    for (place, sp) in ordered.into_iter().enumerate() {
        let face = speed_option_face(
            p,
            pk,
            row_item,
            offered,
            sp.as_deref(),
            place == active_idx,
            &layout,
        );
        options.push(face.on_press(move |s: &mut S, tx: &mut Tx| {
            tx.instant();
            set_speed(s, sp.clone(), true);
        }));
    }
    finish_speed_submenu(p, &row_item.model.name, surface, options, &layout)
}
