//! Interface of the applications drawn each frame (`APICA::Button`, `APICA::Slider`…): each
//! call draws its widget and says what the user did with it. The widgets are placed on the
//! screen (in logical pixels, without the camera) and written with the built-in font.

use crate::host::render::text::{measure_text, truncate_text};
use crate::host::types::{Rgba, Shape, ShapeKind};
use std::collections::HashMap;

/// Size of the text of the widgets.
pub const TEXT_SIZE: f64 = 14.0;
/// Height of a line of a widget: a text field, a list, a tab.
pub const ROW_HEIGHT: f64 = 28.0;
/// Side of the box of a checkbox.
pub const CHECK_SIZE: f64 = 18.0;
/// Height of a slider, and diameter of its handle.
pub const SLIDER_HEIGHT: f64 = 20.0;
/// Width of the bar of a scroll area.
pub const SCROLLBAR_WIDTH: f64 = 8.0;
/// Logical pixels a step of the wheel scrolls by.
pub const SCROLL_STEP: f64 = 40.0;
/// Seconds the cursor stays on a place before its tooltip shows.
pub const TOOLTIP_DELAY: f64 = 0.5;
/// Longest text of a text field, in characters.
pub const MAX_INPUT_LENGTH: usize = 1024;
/// Most scroll areas whose position is remembered.
const MAX_SCROLL_AREAS: usize = 256;

const PADDING: f64 = 8.0;
const RADIUS: f32 = 4.0;
const BACKGROUND: Rgba = (43, 47, 58, 255);
const HOVERED: Rgba = (59, 66, 82, 255);
const HELD: Rgba = (76, 86, 106, 255);
const BORDER: Rgba = (76, 86, 106, 255);
const ACCENT: Rgba = (94, 129, 172, 255);
const TEXT: Rgba = (236, 239, 244, 255);
const TOOLTIP: Rgba = (30, 32, 40, 240);

/// What the widgets know of the mouse and the keyboard in this frame, in logical pixels on
/// the screen.
#[derive(Debug, Clone, Default)]
pub struct UiInput {
    pub mouse: (f64, f64),
    /// Where the left button was pressed last.
    pub press: (f64, f64),
    pub left_pressed: bool,
    pub left_just_pressed: bool,
    pub left_just_released: bool,
    /// Wheel movement, in lines (positive: away from the user).
    pub wheel: f64,
    /// Typed during the frame.
    pub typed: String,
    /// Backspace pressed or repeated during the frame.
    pub erase: bool,
    /// Enter or Escape pressed during the frame.
    pub leave: bool,
    /// Seconds of the frame.
    pub delta_time: f64,
    /// Seconds since the start, for the caret.
    pub clock: f64,
    /// Size of the screen in logical pixels.
    pub screen: (f64, f64),
}

/// What a widget draws.
#[derive(Debug, Clone, PartialEq)]
pub enum UiDraw {
    Shape(Shape),
    Text { text: String, x: f64, y: f64, color: Rgba },
    /// Keeps the next draws in the rectangle, until `EndClip`.
    BeginClip([f64; 4]),
    EndClip,
}

/// A widget and what it is given.
#[derive(Debug, Clone, PartialEq)]
pub enum Widget<'a> {
    Button { rect: [f64; 4], text: &'a str },
    Checkbox { position: (f64, f64), text: &'a str, checked: bool },
    Slider { position: (f64, f64), width: f64, value: f64, range: (f64, f64) },
    ProgressBar { rect: [f64; 4], value: f64 },
    TextInput { id: &'a str, position: (f64, f64), width: f64, text: &'a str },
    Dropdown { id: &'a str, position: (f64, f64), width: f64, options: &'a [String], selected: u64 },
    TabBar { position: (f64, f64), width: f64, tabs: &'a [String], selected: u64 },
    BeginScrollArea { id: &'a str, rect: [f64; 4], content_height: f64 },
    EndScrollArea,
    Tooltip { rect: [f64; 4], text: &'a str },
}

/// What the user did with a widget.
#[derive(Debug, Clone, PartialEq)]
pub enum WidgetResult {
    Nothing,
    Bool(bool),
    Number(f64),
    Index(u64),
    /// The text of a text field, and whether it changed.
    Text(String, bool),
}

/// What the widgets remember from one frame to the next.
#[derive(Debug, Clone, Default)]
pub struct Ui {
    /// Text field that receives the keyboard.
    focused: Option<String>,
    /// List open under its dropdown.
    open_dropdown: Option<String>,
    /// Position of each scroll area.
    scrolls: HashMap<String, f64>,
    /// Scroll areas begun and not ended.
    open_areas: usize,
    /// Place the cursor stays on, and for how long.
    hovered: Option<([f64; 4], f64)>,
}

fn inside([x, y, width, height]: [f64; 4], (px, py): (f64, f64)) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

fn rect_shape([x, y, width, height]: [f64; 4], color: Rgba) -> UiDraw {
    UiDraw::Shape(Shape::rounded(x as f32, y as f32, width as f32, height as f32, RADIUS, color))
}

fn border_shape([x, y, width, height]: [f64; 4], color: Rgba) -> UiDraw {
    UiDraw::Shape(Shape::rounded(x as f32, y as f32, width as f32, height as f32, RADIUS, color).outlined(1.0))
}

fn text_size(text: &str) -> (f64, f64) {
    measure_text(None, text, TEXT_SIZE)
}

/// `text` centred vertically in `rect`, from its left side plus `PADDING` (centred
/// horizontally with `centred`), cut to its width.
fn text_in(rect: [f64; 4], text: &str, centred: bool) -> UiDraw {
    let [x, y, width, height] = rect;
    let text = truncate_text(None, text, (width - 2.0 * PADDING).max(0.0), TEXT_SIZE);
    let (text_width, text_height) = text_size(&text);
    let left = if centred { x + (width - text_width) / 2.0 } else { x + PADDING };
    UiDraw::Text { text, x: left, y: y + (height - text_height) / 2.0, color: TEXT }
}

impl Ui {
    /// Draws `widget` in `draws`; `Err` holds the reason it cannot be.
    pub fn run(&mut self, widget: Widget, input: &UiInput, draws: &mut Vec<UiDraw>) -> Result<WidgetResult, String> {
        Ok(match widget {
            Widget::Button { rect, text } => {
                let hovered = inside(rect, input.mouse);
                let held = input.left_pressed && hovered && inside(rect, input.press);
                draws.push(rect_shape(rect, if held { HELD } else if hovered { HOVERED } else { BACKGROUND }));
                draws.push(border_shape(rect, BORDER));
                draws.push(text_in(rect, text, true));
                WidgetResult::Bool(self.clicked(rect, input))
            }
            Widget::Checkbox { position: (x, y), text, checked } => {
                let label_width = if text.is_empty() { 0.0 } else { PADDING + text_size(text).0 };
                let area = [x, y, CHECK_SIZE + label_width, CHECK_SIZE];
                let checked = checked ^ self.clicked(area, input);
                let square = [x, y, CHECK_SIZE, CHECK_SIZE];
                draws.push(rect_shape(square, if inside(area, input.mouse) { HOVERED } else { BACKGROUND }));
                draws.push(border_shape(square, BORDER));
                if checked {
                    draws.push(rect_shape([x + 4.0, y + 4.0, CHECK_SIZE - 8.0, CHECK_SIZE - 8.0], ACCENT));
                }
                if !text.is_empty() {
                    let (_, height) = text_size(text);
                    let (x, y) = (x + CHECK_SIZE + PADDING, y + (CHECK_SIZE - height) / 2.0);
                    draws.push(UiDraw::Text { text: text.to_string(), x, y, color: TEXT });
                }
                WidgetResult::Bool(checked)
            }
            Widget::Slider { position: (x, y), width, value, range: (min, max) } => {
                let half = SLIDER_HEIGHT / 2.0;
                let area = [x - half, y, width + SLIDER_HEIGHT, SLIDER_HEIGHT];
                let mut value = value.clamp(min, max);
                if input.left_pressed && inside(area, input.press) && width > 0.0 {
                    let t = ((input.mouse.0 - x) / width).clamp(0.0, 1.0);
                    value = min + (max - min) * t;
                }
                let t = if max > min { (value - min) / (max - min) } else { 0.0 };
                let track = [x, y + half - 2.0, width, 4.0];
                draws.push(rect_shape(track, BACKGROUND));
                draws.push(rect_shape([x, track[1], width * t, 4.0], ACCENT));
                let handle = Shape::ellipse((x + width * t) as f32, (y + half) as f32, half as f32, half as f32, TEXT);
                draws.push(UiDraw::Shape(handle));
                WidgetResult::Number(value)
            }
            Widget::ProgressBar { rect, value } => {
                let value = if value.is_nan() { 0.0 } else { value.clamp(0.0, 1.0) };
                draws.push(rect_shape(rect, BACKGROUND));
                if value > 0.0 {
                    draws.push(rect_shape([rect[0], rect[1], rect[2] * value, rect[3]], ACCENT));
                }
                draws.push(border_shape(rect, BORDER));
                WidgetResult::Nothing
            }
            Widget::TextInput { id, position: (x, y), width, text } => self.text_input(id, [x, y, width, ROW_HEIGHT], text, input, draws),
            Widget::Dropdown { id, position: (x, y), width, options, selected } => {
                self.dropdown(id, [x, y, width, ROW_HEIGHT], options, selected, input, draws)
            }
            Widget::TabBar { position: (x, y), width, tabs, selected } => {
                let mut selected = selected;
                if !tabs.is_empty() {
                    let tab_width = width / tabs.len() as f64;
                    for i in 0..tabs.len() {
                        let rect = [x + tab_width * i as f64, y, tab_width, ROW_HEIGHT];
                        if input.left_just_pressed && inside(rect, input.mouse) {
                            selected = i as u64;
                        }
                    }
                    for (i, tab) in tabs.iter().enumerate() {
                        let rect = [x + tab_width * i as f64, y, tab_width, ROW_HEIGHT];
                        let color = if selected == i as u64 {
                            ACCENT
                        } else if inside(rect, input.mouse) {
                            HOVERED
                        } else {
                            BACKGROUND
                        };
                        draws.push(rect_shape(rect, color));
                        draws.push(text_in(rect, tab, true));
                    }
                }
                WidgetResult::Index(selected)
            }
            Widget::BeginScrollArea { id, rect, content_height } => {
                let [x, y, width, height] = rect;
                let room = (content_height - height).max(0.0);
                let mut offset = self.scrolls.get(id).copied().unwrap_or(0.0);
                if inside(rect, input.mouse) {
                    offset -= input.wheel * SCROLL_STEP;
                }
                let bar = [x + width - SCROLLBAR_WIDTH, y, SCROLLBAR_WIDTH, height];
                if room > 0.0 && input.left_pressed && inside(bar, input.press) {
                    let thumb = height * height / content_height;
                    let t = ((input.mouse.1 - y - thumb / 2.0) / (height - thumb)).clamp(0.0, 1.0);
                    offset = room * t;
                }
                let offset = offset.clamp(0.0, room);
                if self.scrolls.contains_key(id) || self.scrolls.len() < MAX_SCROLL_AREAS {
                    self.scrolls.insert(id.to_string(), offset);
                }
                draws.push(rect_shape(rect, BACKGROUND));
                if room > 0.0 {
                    let thumb = height * height / content_height;
                    let top = y + (height - thumb) * offset / room;
                    draws.push(rect_shape([bar[0], top, SCROLLBAR_WIDTH, thumb], HELD));
                }
                draws.push(UiDraw::BeginClip([x, y, (width - SCROLLBAR_WIDTH).max(0.0), height]));
                self.open_areas += 1;
                WidgetResult::Number(offset)
            }
            Widget::EndScrollArea => {
                if self.open_areas == 0 {
                    return Err(String::from("no scroll area was begun with `APICA::BeginScrollArea`"));
                }
                self.open_areas -= 1;
                draws.push(UiDraw::EndClip);
                WidgetResult::Nothing
            }
            Widget::Tooltip { rect, text } => {
                if inside(rect, input.mouse) {
                    let time = match self.hovered {
                        Some((place, time)) if place == rect => time + input.delta_time,
                        _ => 0.0,
                    };
                    self.hovered = Some((rect, time));
                    if time >= TOOLTIP_DELAY && !text.is_empty() {
                        let (width, height) = text_size(text);
                        let (width, height) = (width + 2.0 * PADDING, height + 2.0 * PADDING);
                        // Below the cursor, kept on the screen.
                        let left = (input.mouse.0 + 12.0).min(input.screen.0 - width).max(0.0);
                        let top = (input.mouse.1 + 16.0).min(input.screen.1 - height).max(0.0);
                        let tip = [left, top, width, height];
                        draws.push(rect_shape(tip, TOOLTIP));
                        draws.push(border_shape(tip, BORDER));
                        draws.push(UiDraw::Text { text: text.to_string(), x: left + PADDING, y: top + PADDING, color: TEXT });
                    }
                } else if self.hovered.is_some_and(|(place, _)| place == rect) {
                    self.hovered = None;
                }
                WidgetResult::Nothing
            }
        })
    }

    /// Whether the left button was pressed and released on `rect` (released in this frame).
    fn clicked(&self, rect: [f64; 4], input: &UiInput) -> bool {
        input.left_just_released && inside(rect, input.mouse) && inside(rect, input.press)
    }

    fn text_input(&mut self, id: &str, rect: [f64; 4], text: &str, input: &UiInput, draws: &mut Vec<UiDraw>) -> WidgetResult {
        let is_focused = |ui: &Self| ui.focused.as_deref() == Some(id);
        if input.left_just_pressed {
            if inside(rect, input.mouse) {
                self.focused = Some(id.to_string());
            } else if is_focused(self) {
                self.focused = None;
            }
        }
        let mut text = text.to_string();
        let mut changed = false;
        if is_focused(self) {
            if input.erase && text.pop().is_some() {
                changed = true;
            }
            for c in input.typed.chars().filter(|c| !c.is_control()) {
                if text.chars().count() < MAX_INPUT_LENGTH {
                    text.push(c);
                    changed = true;
                }
            }
            if input.leave {
                self.focused = None;
            }
        }
        let focused = is_focused(self);
        draws.push(rect_shape(rect, BACKGROUND));
        draws.push(border_shape(rect, if focused { ACCENT } else { BORDER }));
        // The end of the text, where it is written.
        let room = (rect[2] - 2.0 * PADDING).max(0.0);
        let shown: String = {
            let chars: Vec<char> = text.chars().collect();
            let mut start = 0;
            while start < chars.len() && text_size(&chars[start..].iter().collect::<String>()).0 > room {
                start += 1;
            }
            chars[start..].iter().collect()
        };
        let (width, height) = text_size(&shown);
        let top = rect[1] + (rect[3] - height) / 2.0;
        draws.push(UiDraw::Text { text: shown, x: rect[0] + PADDING, y: top, color: TEXT });
        if focused && input.clock.fract() < 0.5 {
            let caret = Shape::boxed(ShapeKind::Rectangle, (rect[0] + PADDING + width) as f32, top as f32, 2.0, height as f32, TEXT);
            draws.push(UiDraw::Shape(caret));
        }
        WidgetResult::Text(text, changed)
    }

    fn dropdown(
        &mut self,
        id: &str,
        rect: [f64; 4],
        options: &[String],
        selected: u64,
        input: &UiInput,
        draws: &mut Vec<UiDraw>,
    ) -> WidgetResult {
        let mut selected = selected;
        let was_open = self.open_dropdown.as_deref() == Some(id);
        let item = |i: usize| [rect[0], rect[1] + rect[3] * (i + 1) as f64, rect[2], rect[3]];
        if input.left_just_pressed {
            if inside(rect, input.mouse) {
                self.open_dropdown = if was_open { None } else { Some(id.to_string()) };
            } else if was_open {
                if let Some(i) = (0..options.len()).find(|&i| inside(item(i), input.mouse)) {
                    selected = i as u64;
                }
                self.open_dropdown = None;
            }
        }
        let shown = usize::try_from(selected).ok().and_then(|i| options.get(i)).map_or("", String::as_str);
        draws.push(rect_shape(rect, if inside(rect, input.mouse) { HOVERED } else { BACKGROUND }));
        draws.push(border_shape(rect, BORDER));
        draws.push(text_in([rect[0], rect[1], rect[2] - ROW_HEIGHT / 2.0, rect[3]], shown, false));
        // The arrow.
        let (cx, cy) = ((rect[0] + rect[2] - PADDING - 5.0) as f32, (rect[1] + rect[3] / 2.0) as f32);
        draws.push(UiDraw::Shape(Shape::triangle([[cx - 5.0, cy - 3.0], [cx + 5.0, cy - 3.0], [cx, cy + 3.0]], TEXT)));
        if self.open_dropdown.as_deref() == Some(id) {
            for (i, option) in options.iter().enumerate() {
                let place = item(i);
                let color = if inside(place, input.mouse) {
                    HOVERED
                } else if i as u64 == selected {
                    HELD
                } else {
                    BACKGROUND
                };
                draws.push(UiDraw::Shape(Shape::boxed(
                    ShapeKind::Rectangle,
                    place[0] as f32,
                    place[1] as f32,
                    place[2] as f32,
                    place[3] as f32,
                    color,
                )));
                draws.push(text_in(place, option, false));
            }
        }
        WidgetResult::Index(selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(mouse: (f64, f64)) -> UiInput {
        UiInput { mouse, press: mouse, screen: (800.0, 600.0), ..UiInput::default() }
    }

    #[test]
    fn buttons_are_clicked_when_released_on_them() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let button = Widget::Button { rect: [10.0, 10.0, 100.0, 30.0], text: "OK" };
        let pressed = UiInput { left_pressed: true, left_just_pressed: true, ..input((20.0, 20.0)) };
        assert_eq!(ui.run(button.clone(), &pressed, &mut draws), Ok(WidgetResult::Bool(false)));
        let released = UiInput { left_just_released: true, ..input((20.0, 20.0)) };
        assert_eq!(ui.run(button.clone(), &released, &mut draws), Ok(WidgetResult::Bool(true)));
        // Pressed elsewhere.
        let elsewhere = UiInput { left_just_released: true, press: (500.0, 500.0), ..input((20.0, 20.0)) };
        assert_eq!(ui.run(button, &elsewhere, &mut draws), Ok(WidgetResult::Bool(false)));
        assert!(draws.iter().any(|draw| matches!(draw, UiDraw::Text { text, .. } if text == "OK")));
    }

    #[test]
    fn sliders_follow_the_cursor() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let slider = Widget::Slider { position: (0.0, 0.0), width: 100.0, value: 5.0, range: (0.0, 10.0) };
        assert_eq!(ui.run(slider.clone(), &input((25.0, 10.0)), &mut draws), Ok(WidgetResult::Number(5.0)));
        let dragged = UiInput { left_pressed: true, press: (50.0, 10.0), ..input((25.0, 10.0)) };
        assert_eq!(ui.run(slider, &dragged, &mut draws), Ok(WidgetResult::Number(2.5)));
    }

    #[test]
    fn text_fields_take_the_keyboard_once_clicked() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let field = |text| Widget::TextInput { id: "name", position: (0.0, 0.0), width: 200.0, text };
        let typing = UiInput { typed: String::from("ab"), ..input((10.0, 10.0)) };
        assert_eq!(ui.run(field("x"), &typing, &mut draws), Ok(WidgetResult::Text(String::from("x"), false)));
        let click = UiInput { left_just_pressed: true, left_pressed: true, ..typing.clone() };
        assert_eq!(ui.run(field("x"), &click, &mut draws), Ok(WidgetResult::Text(String::from("xab"), true)));
        let erase = UiInput { erase: true, leave: true, ..input((10.0, 10.0)) };
        assert_eq!(ui.run(field("xab"), &erase, &mut draws), Ok(WidgetResult::Text(String::from("xa"), true)));
        // Left with Enter.
        assert_eq!(ui.run(field("xa"), &typing, &mut draws), Ok(WidgetResult::Text(String::from("xa"), false)));
    }

    #[test]
    fn dropdowns_open_then_choose() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let options = [String::from("Low"), String::from("High")];
        let dropdown = Widget::Dropdown { id: "quality", position: (0.0, 0.0), width: 100.0, options: &options, selected: 0 };
        let click = |mouse| UiInput { left_just_pressed: true, left_pressed: true, ..input(mouse) };
        assert_eq!(ui.run(dropdown.clone(), &click((10.0, 10.0)), &mut draws), Ok(WidgetResult::Index(0)));
        // The second item, under the first.
        assert_eq!(ui.run(dropdown.clone(), &click((10.0, 70.0)), &mut draws), Ok(WidgetResult::Index(1)));
        // Closed: the same place chooses nothing.
        assert_eq!(ui.run(dropdown, &click((10.0, 70.0)), &mut draws), Ok(WidgetResult::Index(0)));
    }

    #[test]
    fn scroll_areas() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let area = Widget::BeginScrollArea { id: "list", rect: [0.0, 0.0, 100.0, 100.0], content_height: 300.0 };
        let wheel = UiInput { wheel: -10.0, ..input((50.0, 50.0)) };
        assert_eq!(ui.run(area.clone(), &wheel, &mut draws), Ok(WidgetResult::Number(200.0)));
        assert_eq!(ui.run(Widget::EndScrollArea, &wheel, &mut draws), Ok(WidgetResult::Nothing));
        assert!(ui.run(Widget::EndScrollArea, &wheel, &mut draws).is_err());
        // Remembered.
        assert_eq!(ui.run(area, &input((500.0, 500.0)), &mut draws), Ok(WidgetResult::Number(200.0)));
    }

    #[test]
    fn tooltips_wait() {
        let mut ui = Ui::default();
        let mut draws = Vec::new();
        let tooltip = Widget::Tooltip { rect: [0.0, 0.0, 50.0, 50.0], text: "Help" };
        let hover = UiInput { delta_time: 0.3, ..input((10.0, 10.0)) };
        for _ in 0..2 {
            ui.run(tooltip.clone(), &hover, &mut draws).unwrap();
        }
        assert!(draws.is_empty());
        ui.run(tooltip, &hover, &mut draws).unwrap();
        assert!(draws.iter().any(|draw| matches!(draw, UiDraw::Text { text, .. } if text == "Help")));
    }
}
