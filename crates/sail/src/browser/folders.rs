//! Folders of tabs in a space, as in Arc: a row that opens and closes,
//! with its tabs under it; a tab goes in from its menu or by dragging it
//! onto the folder.

use gpui::{
    AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Point, SharedString, SpringAnimation, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::Input;
use gpui_component::native_menu::NativeMenu;
use sail_core::TabId;

use super::{
    Browser, DeleteFolder, DraggedTab, DropTarget, Folder, MoveTabToFolder, NewFolderWithTab, Place, RenameFolder,
};
use crate::widgets::icon;
use crate::{motion, style};

impl Browser {
    /// Puts a tab in a folder, or out of the folders.
    pub(super) fn put_in_folder(&mut self, id: TabId, folder: Option<u64>, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(id) {
            tab.folder = folder;
        }
        self.changed(cx);
    }

    pub(super) fn on_move_tab_to_folder(&mut self, action: &MoveTabToFolder, _: &mut Window, cx: &mut Context<Self>) {
        self.put_in_folder(action.0, action.1, cx);
    }

    pub(super) fn on_new_folder_with_tab(&mut self, action: &NewFolderWithTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Place::Space(space)) = self.tab(action.0).map(|tab| tab.place) else { return };
        let id = self.next_id();
        let Some(space) = self.spaces.iter_mut().find(|other| other.id == space) else { return };
        space.folders.push(Folder { id, name: "Nuova cartella".into(), open: true });
        self.put_in_folder(action.0, Some(id), cx);
        self.start_rename(id, window, cx);
    }

    pub(super) fn on_rename_folder(&mut self, action: &RenameFolder, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename(action.0, window, cx);
    }

    pub(super) fn on_delete_folder(&mut self, action: &DeleteFolder, _: &mut Window, cx: &mut Context<Self>) {
        for space in &mut self.spaces {
            space.folders.retain(|folder| folder.id != action.0);
        }
        for tab in &mut self.tabs {
            if tab.folder == Some(action.0) {
                tab.folder = None;
            }
        }
        self.changed(cx);
    }

    fn toggle_folder(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(folder) = self.spaces.iter_mut().flat_map(|space| space.folders.iter_mut()).find(|folder| folder.id == id) {
            folder.open = !folder.open;
        }
        self.changed(cx);
    }

    fn show_folder_menu(&mut self, id: u64, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        NativeMenu::new()
            .menu("Rinomina cartella", Box::new(RenameFolder(id)))
            .separator()
            .menu("Elimina cartella", Box::new(DeleteFolder(id)))
            .show(position, window, cx);
    }

    /// The space's tabs: each folder, with its tabs under it when open,
    /// then the tabs outside the folders.
    pub(super) fn render_space_tabs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let space = self.current_space();
        let tabs: Vec<&super::Tab> = self.space_tabs(space.id).collect();
        let mut rows = Vec::new();
        for folder in &space.folders {
            let inside: Vec<&super::Tab> = tabs.iter().copied().filter(|tab| tab.folder == Some(folder.id)).collect();
            rows.push(self.render_folder(folder, inside.len(), cx));
            if folder.open {
                rows.extend(inside.into_iter().map(|tab| self.render_tab(tab, cx).into_any_element()));
            }
        }
        rows.extend(
            tabs.into_iter()
                .filter(|tab| tab.folder.is_none_or(|folder| !space.folders.iter().any(|other| other.id == folder)))
                .map(|tab| self.render_tab(tab, cx).into_any_element()),
        );
        rows
    }

    fn render_folder(&self, folder: &Folder, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = folder.id;
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.space == id).map(|renaming| renaming.input.clone());
        div()
            .id(("folder", id as usize))
            .mt(px(2.))
            .h(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(8.))
            .pr(px(8.))
            .rounded(px(8.))
            .text_size(px(13.))
            .text_color(style::muted())
            .cursor_pointer()
            .hover(|row| row.bg(style::veil(0.05)))
            .active(|row| row.bg(style::veil(0.10)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_folder(id, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.show_folder_menu(id, event.position, window, cx)),
            )
            .drag_over::<DraggedTab>(|row, _, _, _| row.bg(style::accent().opacity(0.18)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                cx.stop_propagation();
                this.drop_tab(dragged.id, DropTarget::Folder(id), window, cx);
            }))
            // The chevron turns as the folder opens.
            .child(
                div().size(px(14.)).flex().items_center().justify_center().child(icon("icons/chevron-right.svg", style::faint())).with_spring(
                    ("folder-chevron", id as usize),
                    SpringAnimation::new(motion::LIVELY).to(folder.open),
                    |chevron, phase| chevron.opacity(0.7 + 0.3 * phase.0.clamp(0., 1.)).mt(px(2. * phase.0.clamp(0., 1.))),
                ),
            )
            .child(icon(if folder.open { "icons/folder-open.svg" } else { "icons/folder.svg" }, style::muted()))
            .child(match renaming {
                Some(input) => div().flex_1().text_color(style::text()).child(Input::new(&input).appearance(false).cleanable(false)).into_any_element(),
                None => div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(SharedString::from(folder.name.clone()))
                    .into_any_element(),
            })
            .child(div().text_size(px(11.)).text_color(style::faint_text()).child(count.to_string()))
            .into_any_element()
    }
}
