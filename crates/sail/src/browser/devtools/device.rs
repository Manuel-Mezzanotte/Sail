//! The tools' device view and rendering: the page laid out at a phone's or
//! a tablet's width, told it is one (its user agent), drawn smaller when
//! it does not fit; and the page in the dark or light appearance, with
//! lines around its elements.

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use super::{Browser, chip};
use crate::style;
use crate::widgets::sized_icon;

/// The sights the page can be shown with: none, the color vision
/// deficiencies, blurred sight.
const VISIONS: [(&str, &str); 6] = [
    ("", "Normale"),
    ("protanopia", "Protanopia (senza rosso)"),
    ("deuteranopia", "Deuteranopia (senza verde)"),
    ("tritanopia", "Tritanopia (senza blu)"),
    ("achromatopsia", "Acromatopsia (senza colori)"),
    ("blur", "Vista sfocata"),
];

/// The preferences the page can be told: the tools' name, the CSS feature
/// and its value.
const PREFERENCES: [(&str, &str, &str); 3] = [
    ("reduced-motion", "prefers-reduced-motion", "reduce"),
    ("contrast", "prefers-contrast", "more"),
    ("transparency", "prefers-reduced-transparency", "reduce"),
];

/// A device to lay the page out as.
pub struct Preset {
    pub name: &'static str,
    pub width: f32,
    pub height: f32,
    pub agent: Option<&'static str>,
}

const IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const IPAD: &str = "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const ANDROID: &str = "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

pub const PRESETS: [Preset; 6] = [
    Preset { name: "iPhone 16", width: 393., height: 852., agent: Some(IPHONE) },
    Preset { name: "iPhone SE", width: 375., height: 667., agent: Some(IPHONE) },
    Preset { name: "Pixel 9", width: 412., height: 915., agent: Some(ANDROID) },
    Preset { name: "iPad Air", width: 820., height: 1180., agent: Some(IPAD) },
    Preset { name: "Portatile", width: 1280., height: 800., agent: None },
    Preset { name: "Desktop", width: 1920., height: 1080., agent: None },
];

/// The device view: which preset, turned or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeviceView {
    pub preset: usize,
    pub turned: bool,
}

impl DeviceView {
    fn size(self) -> (f32, f32) {
        let preset = &PRESETS[self.preset];
        if self.turned { (preset.height, preset.width) } else { (preset.width, preset.height) }
    }
}

/// The bar over the page while the device view is on.
pub const BAR: f32 = 40.;

/// Where the page goes in `area` for the device view, and how much smaller
/// it is drawn.
pub fn device_frame(view: DeviceView, area: Bounds<Pixels>) -> (Bounds<Pixels>, f64) {
    let (width, height) = view.size();
    let room_width = f32::from(area.size.width) - 24.;
    let room_height = f32::from(area.size.height) - BAR - 24.;
    let scale = (room_width / width).min(room_height / height).clamp(0.1, 1.);
    let (shown_width, shown_height) = (width * scale, height * scale);
    let origin = Point {
        x: area.origin.x + px((f32::from(area.size.width) - shown_width) / 2.),
        y: area.origin.y + px(BAR + (room_height + 24. - shown_height) / 2.),
    };
    (Bounds { origin, size: gpui::size(px(shown_width), px(shown_height)) }, f64::from(scale))
}

impl Browser {
    /// The device view on or off, from the tools' header.
    pub(super) fn toggle_device(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.device = match tools.device {
            Some(_) => None,
            None => Some(DeviceView { preset: 0, turned: false }),
        };
        self.apply_device(cx);
    }

    fn set_device(&mut self, view: DeviceView, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let agent_before = tools.device.and_then(|before| PRESETS[before.preset].agent);
        tools.device = Some(view);
        if agent_before != PRESETS[view.preset].agent {
            self.apply_device(cx);
        } else {
            cx.notify();
        }
    }

    /// The page told what it runs on, and loaded again.
    pub(super) fn apply_device(&mut self, cx: &mut Context<Self>) {
        let agent = self.devtools.as_ref().and_then(|tools| tools.device).and_then(|view| PRESETS[view.preset].agent);
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.set_user_agent(agent);
            if agent.is_none() {
                web.set_magnification(1.);
            }
            web.reload();
        }
        cx.notify();
    }

    /// The bar over the page with the devices to choose from.
    pub(in crate::browser) fn render_device_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.devtools.as_ref()?.device?;
        let (width, height) = view.size();
        let presets = PRESETS.iter().enumerate().map(|(index, preset)| {
            chip(SharedString::from(format!("device-{index}")), preset.name, view.preset == index)
                .on_click(cx.listener(move |this, _, _, cx| this.set_device(DeviceView { preset: index, turned: view.turned }, cx)))
        });
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(BAR))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(10.))
                .border_b_1()
                .border_color(style::veil(0.07))
                .bg(style::color(style::PANEL))
                .child(sized_icon("icons/smartphone.svg", style::accent(), 14.))
                .children(presets)
                .child(div().flex_1())
                .child(div().text_size(px(11.)).text_color(style::muted()).child(SharedString::from(format!("{} × {}", width as u32, height as u32))))
                .child(
                    div()
                        .id("device-turn")
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.08)))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_device(DeviceView { preset: view.preset, turned: !view.turned }, cx)))
                        .child(sized_icon("icons/rotate-cw.svg", style::muted(), 13.)),
                )
                .child(
                    div()
                        .id("device-close")
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.08)))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_device(cx)))
                        .child(sized_icon("icons/x.svg", style::muted(), 13.)),
                )
                .into_any_element(),
        )
    }

    /// The menu of how the page is drawn.
    pub(super) fn show_render_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::native_menu::NativeMenu;
        let Some(tools) = &self.devtools else { return };
        let scheme = tools.page_scheme;
        let outlines = tools.outlines;
        let render = |what: &str| -> Box<dyn gpui::Action> { Box::new(super::super::Render(what.to_string())) };
        let emulated = |feature: &str| tools.emulated.contains(&feature);
        let mut vision = NativeMenu::new();
        for (kind, label) in VISIONS {
            vision = vision.menu_with_check(label, tools.vision == kind, render(&format!("vision-{kind}")));
        }
        let menu = NativeMenu::new()
            .menu_with_check("Pagina come Sail", scheme.is_none(), Box::new(super::super::SetPageScheme(None)))
            .menu_with_check("Pagina scura", scheme == Some(true), Box::new(super::super::SetPageScheme(Some(true))))
            .menu_with_check("Pagina chiara", scheme == Some(false), Box::new(super::super::SetPageScheme(Some(false))))
            .separator()
            .menu_with_check("Come in stampa", tools.media_print, render("print"))
            .menu_with_check("Movimento ridotto", emulated("reduced-motion"), render("reduced-motion"))
            .menu_with_check("Contrasto maggiore", emulated("contrast"), render("contrast"))
            .menu_with_check("Trasparenza ridotta", emulated("transparency"), render("transparency"))
            .submenu("Simula la vista", vision)
            .separator()
            .menu_with_check("Bordi degli elementi", outlines, Box::new(super::super::ToggleOutlines))
            .separator()
            .menu("Ricarica senza cache", Box::new(super::super::ReloadFromOrigin));
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    pub(in crate::browser) fn on_set_page_scheme(&mut self, action: &super::super::SetPageScheme, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.page_scheme = action.0;
        }
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.set_page_appearance(action.0);
        }
        cx.notify();
    }

    pub(in crate::browser) fn on_toggle_outlines(&mut self, _: &super::super::ToggleOutlines, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.outlines = !tools.outlines;
        let on = tools.outlines;
        let _ = self.page_call(format!("__sailOutlines({on})"));
        cx.notify();
    }

    pub(in crate::browser) fn on_render(&mut self, action: &super::super::Render, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let what = action.0.as_str();
        if what == "print" {
            tools.media_print = !tools.media_print;
        } else if let Some(kind) = what.strip_prefix("vision-") {
            tools.vision = VISIONS.iter().find(|(name, _)| *name == kind).map(|(name, _)| *name).unwrap_or("");
        } else if let Some((feature, _, _)) = PREFERENCES.iter().find(|(name, _, _)| *name == what) {
            match tools.emulated.iter().position(|on| on == feature) {
                Some(index) => {
                    tools.emulated.remove(index);
                    let (_, css, _) = PREFERENCES.iter().find(|(name, _, _)| name == feature).expect("known");
                    let _ = self.page_call(format!("__sailEmulate({css:?}, \"\")"));
                }
                None => tools.emulated.push(feature),
            }
        }
        self.apply_page_rendering();
        cx.notify();
    }

    /// What the tools draw on the page, set (again, on a new page).
    pub(super) fn apply_page_rendering(&mut self) {
        let Some(tools) = &self.devtools else { return };
        let Some(web) = self.tab(tools.tab).and_then(|tab| tab.web.clone()) else { return };
        web.set_media_type(tools.media_print.then_some("print"));
        let vision = tools.vision;
        let emulated: Vec<(&str, &str)> =
            PREFERENCES.iter().filter(|(name, _, _)| tools.emulated.contains(name)).map(|(_, css, value)| (*css, *value)).collect();
        let _ = self.page_call(format!("__sailVision({vision:?})"));
        for (css, value) in emulated {
            let _ = self.page_call(format!("__sailEmulate({css:?}, {value:?})"));
        }
    }

    /// The tools closed: the page goes back to how Sail draws it.
    pub(super) fn reset_rendering(&mut self, tools: &super::Devtools) {
        let Some(web) = self.tab(tools.tab).and_then(|tab| tab.web.clone()) else { return };
        if tools.device.is_some() {
            web.set_user_agent(None);
            web.set_magnification(1.);
            web.reload();
        }
        if tools.page_scheme.is_some() {
            web.set_page_appearance(None);
        }
        if tools.outlines {
            web.devtools_eval("__sailOutlines(false)", |_| {});
        }
        web.devtools_eval("__sailMonitor(false)", |_| {});
        if tools.media_print {
            web.set_media_type(None);
        }
        if !tools.vision.is_empty() {
            web.devtools_eval("__sailVision(\"\")", |_| {});
        }
        for (name, css, _) in PREFERENCES {
            if tools.emulated.contains(&name) {
                web.devtools_eval(&format!("__sailEmulate({css:?}, \"\")"), |_| {});
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_a_device_in_the_page() {
        // Tall enough for a phone (852 points, the bar and a margin).
        let area = Bounds { origin: Point { x: px(0.), y: px(0.) }, size: gpui::size(px(1000.), px(940.)) };
        let (frame, scale) = device_frame(DeviceView { preset: 0, turned: false }, area);
        assert!((scale - 1.).abs() < 0.001);
        assert_eq!(f32::from(frame.size.width), 393.);
        let (frame, scale) = device_frame(DeviceView { preset: 5, turned: false }, area);
        assert!(scale < 1.);
        assert!(f32::from(frame.size.width) <= 976.);
    }
}
