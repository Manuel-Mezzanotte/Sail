//! The tools' device view and rendering: the page laid out at a phone's or
//! a tablet's width, told it is one (its user agent), drawn smaller when
//! it does not fit; and the page in the dark or light appearance, with
//! lines around its elements.

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;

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

/// Which size of the list is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chosen {
    Preset(usize),
    /// One of the author's, saved.
    Own(usize),
    /// A size written, not saved.
    Written,
}

/// The device view: its size, what the page is told it runs on, which of
/// the list it is, turned or not.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DeviceView {
    pub width: f32,
    pub height: f32,
    pub agent: Option<&'static str>,
    pub chosen: Chosen,
    pub turned: bool,
}

impl DeviceView {
    fn preset(index: usize, turned: bool) -> Self {
        let preset = &PRESETS[index];
        Self { width: preset.width, height: preset.height, agent: preset.agent, chosen: Chosen::Preset(index), turned }
    }

    fn size(self) -> (f32, f32) {
        if self.turned { (self.height, self.width) } else { (self.width, self.height) }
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
    let scale = (room_width / width).min(room_height / height).clamp(0.05, 1.);
    let (shown_width, shown_height) = (width * scale, height * scale);
    let origin = Point {
        x: area.origin.x + px((f32::from(area.size.width) - shown_width) / 2.),
        y: area.origin.y + px(BAR + (room_height + 24. - shown_height) / 2.),
    };
    (Bounds { origin, size: gpui::size(px(shown_width), px(shown_height)) }, f64::from(scale))
}

/// A size written in a field, in CSS points.
fn written_size(text: &str) -> Option<f32> {
    let number: f32 = text.trim().trim_end_matches("px").trim().parse().ok()?;
    (100. ..=8000.).contains(&number).then_some(number.round())
}

impl Browser {
    /// The device view on or off, from the tools' header.
    pub(super) fn toggle_device(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.device = match tools.device {
            Some(_) => None,
            None => Some(DeviceView::preset(0, false)),
        };
        tools.device_form = false;
        self.apply_device(cx);
    }

    /// For trials: a device of the list, by its number.
    pub(super) fn choose_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < PRESETS.len() {
            let turned = self.devtools.as_ref().and_then(|tools| tools.device).is_some_and(|view| view.turned);
            self.set_device(DeviceView::preset(index, turned), cx);
        }
    }

    fn set_device(&mut self, view: DeviceView, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let agent_before = tools.device.and_then(|before| before.agent);
        tools.device = Some(view);
        if agent_before != view.agent {
            self.apply_device(cx);
        } else {
            cx.notify();
        }
    }

    /// One of the author's sizes.
    fn choose_own(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(device) = cx.global::<crate::settings::Settings>().devtools_devices.get(index).cloned() else { return };
        let turned = self.devtools.as_ref().and_then(|tools| tools.device).is_some_and(|view| view.turned);
        self.set_device(
            DeviceView {
                width: device.width as f32,
                height: device.height as f32,
                agent: device.mobile.then_some(IPHONE),
                chosen: Chosen::Own(index),
                turned,
            },
            cx,
        );
    }

    fn forget_own(&mut self, index: usize, cx: &mut Context<Self>) {
        crate::settings::update(cx, |settings| {
            if index < settings.devtools_devices.len() {
                settings.devtools_devices.remove(index);
            }
        });
        // The one on stays, as a size written.
        if let Some(tools) = &mut self.devtools
            && let Some(view) = &mut tools.device
        {
            match view.chosen {
                Chosen::Own(on) if on == index => view.chosen = Chosen::Written,
                Chosen::Own(on) if on > index => view.chosen = Chosen::Own(on - 1),
                _ => {}
            }
        }
        cx.notify();
    }

    /// The fields to write a size, with the one in view.
    fn open_device_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let Some(view) = tools.device else { return };
        let (width, height) = view.size();
        tools.device_form = true;
        tools.device_mobile = view.agent.is_some();
        let (name, wide, high) = (tools.device_name.clone(), tools.device_width.clone(), tools.device_height.clone());
        name.update(cx, |field, cx| field.set_value("", window, cx));
        wide.update(cx, |field, cx| field.set_value((width as u32).to_string(), window, cx));
        high.update(cx, |field, cx| {
            field.set_value((height as u32).to_string(), window, cx);
        });
        name.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// The size written in the fields, used; saved with its name too.
    pub(super) fn use_device_form(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let width = written_size(&tools.device_width.read(cx).value());
        let height = written_size(&tools.device_height.read(cx).value());
        let (Some(width), Some(height)) = (width, height) else {
            tools.device_error = true;
            cx.notify();
            return;
        };
        tools.device_error = false;
        tools.device_form = false;
        let mobile = tools.device_mobile;
        let name = tools.device_name.read(cx).value().trim().to_string();
        let mut chosen = Chosen::Written;
        if save {
            let name = if name.is_empty() { format!("{} × {}", width as u32, height as u32) } else { name };
            let mut index = 0;
            crate::settings::update(cx, |settings| {
                settings.devtools_devices.push(crate::settings::CustomDevice { name, width: width as u32, height: height as u32, mobile });
                index = settings.devtools_devices.len() - 1;
            });
            chosen = Chosen::Own(index);
        }
        self.set_device(DeviceView { width, height, agent: mobile.then_some(IPHONE), chosen, turned: false }, cx);
    }

    /// The page told what it runs on, and loaded again.
    pub(super) fn apply_device(&mut self, cx: &mut Context<Self>) {
        let agent = self.devtools.as_ref().and_then(|tools| tools.device).and_then(|view| view.agent);
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.set_user_agent(agent);
            if agent.is_none() {
                web.set_magnification(1.);
                web.set_view_scale(1.);
            }
            web.reload();
        }
        cx.notify();
    }

    /// The bar over the page with the devices to choose from, the author's
    /// own too, and the size in view (a click writes another).
    pub(in crate::browser) fn render_device_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tools = self.devtools.as_ref()?;
        let view = tools.device?;
        let (width, height) = view.size();
        let button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .size(px(26.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.08)))
                .child(sized_icon(icon, style::muted(), 13.))
        };
        let mut bar = div()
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
            .child(sized_icon("icons/smartphone.svg", style::accent(), 14.));
        if tools.device_form {
            let field = |input: &gpui::Entity<gpui_component::input::InputState>, width: f32| {
                div()
                    .w(px(width))
                    .flex_none()
                    .h(px(26.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(style::veil(0.06))
                    .border_1()
                    .border_color(if tools.device_error { style::danger().opacity(0.6) } else { style::veil(0.10) })
                    .child(Input::new(input).appearance(false).cleanable(false).with_size(super::field_size()))
            };
            let mobile = tools.device_mobile;
            bar = bar
                .child(div().flex_1().min_w(px(80.)).max_w(px(220.)).child(field(&tools.device_name, 220.)))
                .child(field(&tools.device_width, 64.))
                .child(div().text_size(px(11.)).text_color(style::muted()).child("×"))
                .child(field(&tools.device_height, 64.))
                .child(chip("device-mobile", "Telefono", mobile).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.device_mobile = !tools.device_mobile;
                    }
                    cx.notify();
                })))
                .child(div().flex_1())
                .child(chip("device-use", "Usa", false).on_click(cx.listener(|this, _, _, cx| this.use_device_form(false, cx))))
                .child(chip("device-save", "Salva", true).on_click(cx.listener(|this, _, _, cx| this.use_device_form(true, cx))))
                .child(chip("device-cancel", "Annulla", false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.device_form = false;
                        tools.device_error = false;
                    }
                    cx.notify();
                })));
        } else {
            let presets = PRESETS.iter().enumerate().map(|(index, preset)| {
                chip(SharedString::from(format!("device-{index}")), preset.name, view.chosen == Chosen::Preset(index))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_device(DeviceView::preset(index, view.turned), cx)))
                    .into_any_element()
            });
            let own: Vec<AnyElement> = cx
                .global::<crate::settings::Settings>()
                .devtools_devices
                .iter()
                .enumerate()
                .map(|(index, device)| {
                    let group = SharedString::from(format!("own-device-{index}"));
                    chip(SharedString::from(format!("own-{index}")), device.name.clone(), view.chosen == Chosen::Own(index))
                        .group(group.clone())
                        .gap(px(4.))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_own(index, cx)))
                        .child(
                            div()
                                .id(("own-forget", index))
                                .size(px(14.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .opacity(0.)
                                .group_hover(group, |button| button.opacity(1.))
                                .hover(|button| button.bg(style::veil(0.12)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.forget_own(index, cx);
                                }))
                                .child(sized_icon("icons/x.svg", style::muted(), 9.)),
                        )
                        .into_any_element()
                })
                .collect();
            bar = bar
                .child(div().id("device-list").flex_1().min_w_0().flex().items_center().gap(px(4.)).overflow_x_scroll().children(presets).children(own))
                .child(
                    button("device-add", "icons/plus.svg")
                        .on_click(cx.listener(|this, _, window, cx| this.open_device_form(window, cx))),
                )
                .child(
                    div()
                        .id("device-size")
                        .flex_none()
                        .px(px(6.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|size| size.bg(style::veil(0.07)))
                        .on_click(cx.listener(|this, _, window, cx| this.open_device_form(window, cx)))
                        .text_size(px(11.))
                        .text_color(style::muted())
                        .child(SharedString::from(format!("{} × {}", width as u32, height as u32))),
                )
                .child(
                    button("device-turn", "icons/rotate-cw.svg")
                        .on_click(cx.listener(move |this, _, _, cx| this.set_device(DeviceView { turned: !view.turned, ..view }, cx))),
                );
        }
        Some(
            bar.child(button("device-close", "icons/x.svg").on_click(cx.listener(|this, _, _, cx| this.toggle_device(cx))))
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
            .menu_with_check("Inverti i colori (scuro o chiaro forzato)", tools.inverted, render("invert"))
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
        self.check_rendering(cx);
        cx.notify();
    }

    pub(in crate::browser) fn on_toggle_outlines(&mut self, _: &super::super::ToggleOutlines, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.outlines = !tools.outlines;
        let on = tools.outlines;
        let _ = self.page_call(format!("__sailOutlines({on})"));
        self.check_rendering(cx);
        cx.notify();
    }

    pub(in crate::browser) fn on_render(&mut self, action: &super::super::Render, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let what = action.0.as_str();
        if what == "print" {
            tools.media_print = !tools.media_print;
        } else if what == "invert" {
            tools.inverted = !tools.inverted;
        } else if what == "clear" {
            // Everything as Sail draws it, the device view aside.
            let emulated: Vec<&str> = PREFERENCES.iter().filter(|(name, _, _)| tools.emulated.contains(name)).map(|(_, css, _)| *css).collect();
            for css in emulated {
                let _ = self.page_call(format!("__sailEmulate({css:?}, \"\")"));
            }
            let Some(tools) = &mut self.devtools else { return };
            tools.emulated.clear();
            tools.media_print = false;
            tools.vision = "";
            tools.inverted = false;
            let (scheme, outlines) = (tools.page_scheme.take(), std::mem::take(&mut tools.outlines));
            if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
                if scheme.is_some() {
                    web.set_page_appearance(None);
                }
                if outlines {
                    web.devtools_eval("__sailOutlines(false)", |_| {});
                }
            }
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
        self.check_rendering(cx);
        cx.notify();
    }

    /// Which of the preferences on the page has styles for.
    pub(super) fn check_rendering(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call("__sailRenderCheck()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let check = serde_json::from_str::<serde_json::Value>(&text).ok();
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.render_check = check;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Any change to how the page is drawn is on.
    pub(super) fn rendering_changed(tools: &super::Devtools) -> bool {
        tools.page_scheme.is_some() || tools.media_print || !tools.emulated.is_empty() || !tools.vision.is_empty() || tools.inverted || tools.outlines
    }

    /// Under the tools' header while the page is drawn otherwise: what is
    /// on, what the page does not answer to, and a way back.
    pub(super) fn render_rendering_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tools = self.devtools.as_ref()?;
        if !Self::rendering_changed(tools) {
            return None;
        }
        let mut on: Vec<String> = Vec::new();
        match tools.page_scheme {
            Some(true) => on.push("pagina scura".into()),
            Some(false) => on.push("pagina chiara".into()),
            None => {}
        }
        if tools.media_print {
            on.push("stampa".into());
        }
        for name in &tools.emulated {
            on.push(match *name {
                "reduced-motion" => "movimento ridotto".into(),
                "contrast" => "contrasto maggiore".into(),
                _ => "trasparenza ridotta".into(),
            });
        }
        if let Some((_, label)) = VISIONS.iter().find(|(name, _)| !name.is_empty() && *name == tools.vision) {
            on.push(label.to_lowercase());
        }
        if tools.inverted {
            on.push("colori invertiti".into());
        }
        if tools.outlines {
            on.push("bordi".into());
        }
        // What the page has no styles for.
        let count = |key: &str| tools.render_check.as_ref().and_then(|check| check.get(key)).and_then(serde_json::Value::as_u64);
        let mut deaf: Vec<&str> = Vec::new();
        if tools.page_scheme.is_some() && count("scheme") == Some(0) {
            deaf.push("chiaro e scuro");
        }
        if tools.media_print && count("print") == Some(0) {
            deaf.push("la stampa");
        }
        if tools.emulated.contains(&"reduced-motion") && count("motion") == Some(0) {
            deaf.push("il movimento ridotto");
        }
        if tools.emulated.contains(&"contrast") && count("contrast") == Some(0) {
            deaf.push("il contrasto");
        }
        if tools.emulated.contains(&"transparency") && count("transparency") == Some(0) {
            deaf.push("la trasparenza");
        }
        let unread = count("unread").unwrap_or(0);
        let note = (!deaf.is_empty()).then(|| {
            let mut note = format!("La pagina non ha stili per {}: decide da sé, per esempio dalle sue impostazioni.", deaf.join(", "));
            if deaf.contains(&"chiaro e scuro") && !tools.inverted {
                note.push_str(" Per vederla al contrario: «Inverti i colori».");
            }
            if unread > 0 {
                note.push_str(&format!(" ({unread} fogli di altri siti non letti.)"));
            }
            note
        });
        Some(
            div()
                .flex_none()
                .px(px(12.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .border_b_1()
                .border_color(style::veil(0.07))
                .bg(style::accent().opacity(0.08))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.))
                        .child(sized_icon("icons/palette.svg", style::accent(), 12.))
                        .child(div().flex_1().min_w_0().text_color(style::text()).child(SharedString::from(format!("Resa: {}", on.join(", ")))))
                        .child(
                            div()
                                .id("render-clear")
                                .flex_none()
                                .text_color(style::accent())
                                .cursor_pointer()
                                .hover(|link| link.text_color(style::text()))
                                .on_click(cx.listener(|this, _, window, cx| this.on_render(&super::super::Render("clear".into()), window, cx)))
                                .child("Togli tutto"),
                        ),
                )
                .children(note.map(|note| div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(note))))
                .into_any_element(),
        )
    }

    /// What the tools draw on the page, set (again, on a new page).
    pub(super) fn apply_page_rendering(&mut self) {
        let Some(tools) = &self.devtools else { return };
        let Some(web) = self.tab(tools.tab).and_then(|tab| tab.web.clone()) else { return };
        web.set_media_type(tools.media_print.then_some("print"));
        let vision = tools.vision;
        let emulated: Vec<(&str, &str)> =
            PREFERENCES.iter().filter(|(name, _, _)| tools.emulated.contains(name)).map(|(_, css, value)| (*css, *value)).collect();
        let inverted = tools.inverted;
        let _ = self.page_call(format!("__sailVision({vision:?})"));
        let _ = self.page_call(format!("__sailInvert({inverted})"));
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
            web.set_view_scale(1.);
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
        if tools.inverted {
            web.devtools_eval("__sailInvert(false)", |_| {});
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
        let (frame, scale) = device_frame(DeviceView::preset(0, false), area);
        assert!((scale - 1.).abs() < 0.001);
        assert_eq!(f32::from(frame.size.width), 393.);
        let (frame, scale) = device_frame(DeviceView::preset(5, false), area);
        assert!(scale < 1.);
        assert!(f32::from(frame.size.width) <= 976.);
        assert_eq!(written_size("1440"), Some(1440.));
        assert_eq!(written_size(" 390px "), Some(390.));
        assert_eq!(written_size("20"), None);
    }
}
