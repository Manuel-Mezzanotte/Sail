//! The menu bar and the keys. The keys work while a page has the keyboard
//! too: GPUI sees them before WebKit, and Copy and Paste go to whoever has
//! the keyboard through macOS's own editing actions.

use gpui::{App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

use crate::library::{NewPrivateWindow, NewWindow};
use crate::settings::{self, Settings};
use crate::browser::{
    AddressEscape, CloseTab, CloseWindow, DuplicateTab, Find, FindNext, FindPrevious, FocusAddress,
    GoBack, GoForward, NewSpace, NewTab, NextSpace, NextTab, PreviousSpace, PreviousTab, Print,
    Reload, ReloadFromOrigin, ReopenClosedTab, ReopenClosedWindow, SaveAsPdf, SelectTabNumber, SharePage, ShowHistory,
    AddToDock, EditBoost, EndSplit, ReaderMode, ShowArchive, ShowInspector, ShowWebKitInspector, StopLoading, TranslatePage, SuggestionDown, SuggestionUp, ToggleFavorite, ToggleMute,
    TogglePictureInPicture, ToggleSidebar, GoHome, ShowDownloads, ShowActivities, ShowNotes, ShowTime, ShowBookmarks, ToggleBookmark, ViewSource, ZoomIn, ZoomOut, ZoomReset,
};

actions!(sail, [Quit, HideSail, HideOtherApps, ShowAllApps, Minimize, ToggleSidebarPip, OpenSettings, About, ShowMemoryLog, LogMemoryNow]);

pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &HideSail, cx| cx.hide());
    cx.on_action(|_: &HideOtherApps, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAllApps, cx| cx.unhide_other_apps());
    cx.on_action(|_: &ToggleSidebarPip, cx| {
        settings::update(cx, |settings| settings.pip_in_sidebar = !settings.pip_in_sidebar);
        set_menus(cx);
    });
    cx.on_action(|_: &OpenSettings, cx| crate::settings_window::open(cx));
    cx.on_action(|_: &About, _| sail_webkit::system::show_about_panel());
    cx.on_action(|_: &ShowMemoryLog, _| crate::memory_log::show());
    cx.on_action(|_: &LogMemoryNow, cx| crate::memory_log::sample_now(cx));
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });

    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-h", HideSail, None),
        KeyBinding::new("cmd-alt-h", HideOtherApps, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-n", NewWindow, None),
        KeyBinding::new("cmd-alt-n", NewPrivateWindow, None),
        KeyBinding::new("cmd-shift-w", CloseWindow, None),
        KeyBinding::new("cmd-t", NewTab, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("cmd-l", FocusAddress, None),
        KeyBinding::new("cmd-r", Reload, None),
        KeyBinding::new("cmd-[", GoBack, None),
        KeyBinding::new("cmd-]", GoForward, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("cmd-shift-]", NextTab, None),
        KeyBinding::new("cmd-shift-[", PreviousTab, None),
        KeyBinding::new("cmd-shift-p", TogglePictureInPicture, None),
        KeyBinding::new("cmd-d", ToggleFavorite, None),
        KeyBinding::new("cmd-shift-n", NewSpace, None),
        KeyBinding::new("cmd-alt-right", NextSpace, None),
        KeyBinding::new("cmd-alt-left", PreviousSpace, None),
        KeyBinding::new("cmd-shift-t", ReopenClosedTab, None),
        KeyBinding::new("cmd-f", Find, None),
        KeyBinding::new("cmd-s", ToggleSidebar, None),
        KeyBinding::new("cmd-shift-j", ShowDownloads, None),
        KeyBinding::new("cmd-shift-h", GoHome, None),
        KeyBinding::new("cmd-shift-k", ShowActivities, None),
        KeyBinding::new("cmd-shift-e", ShowNotes, None),
        KeyBinding::new("cmd-shift-u", ShowTime, None),
        KeyBinding::new("cmd-shift-b", ShowBookmarks, None),
        KeyBinding::new("cmd-shift-d", ToggleBookmark, None),
        KeyBinding::new("cmd-y", ShowHistory, None),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("cmd-shift-g", FindPrevious, None),
        KeyBinding::new("cmd-p", Print, None),
        // ⌘+ is its own key on an Italian keyboard, ⌘= on an American one.
        KeyBinding::new("cmd-+", ZoomIn, None),
        KeyBinding::new("cmd-=", ZoomIn, None),
        KeyBinding::new("cmd-shift-=", ZoomIn, None),
        KeyBinding::new("cmd--", ZoomOut, None),
        KeyBinding::new("cmd-0", ZoomReset, None),
        KeyBinding::new("cmd-shift-r", ReloadFromOrigin, None),
        KeyBinding::new("cmd-alt-r", ReaderMode, None),
        KeyBinding::new("cmd-alt-shift-t", ReopenClosedWindow, None),
        KeyBinding::new("cmd-.", StopLoading, None),
        KeyBinding::new("cmd-shift-m", ToggleMute, None),
        KeyBinding::new("cmd-alt-i", ShowInspector, None),
        KeyBinding::new("cmd-alt-u", ViewSource, None),
        KeyBinding::new("cmd-1", SelectTabNumber(1), None),
        KeyBinding::new("cmd-2", SelectTabNumber(2), None),
        KeyBinding::new("cmd-3", SelectTabNumber(3), None),
        KeyBinding::new("cmd-4", SelectTabNumber(4), None),
        KeyBinding::new("cmd-5", SelectTabNumber(5), None),
        KeyBinding::new("cmd-6", SelectTabNumber(6), None),
        KeyBinding::new("cmd-7", SelectTabNumber(7), None),
        KeyBinding::new("cmd-8", SelectTabNumber(8), None),
        KeyBinding::new("cmd-9", SelectTabNumber(9), None),
        // In the address bar: move through the suggestions, or give up.
        KeyBinding::new("up", SuggestionUp, Some("Input")),
        KeyBinding::new("down", SuggestionDown, Some("Input")),
        KeyBinding::new("escape", AddressEscape, Some("Input")),
    ]);

    set_menus(cx);
}

/// Sets the menu bar again, after a checked item changed elsewhere.
pub fn refresh(cx: &mut App) {
    set_menus(cx);
}

/// The menu bar; set again when a checked item changes.
fn set_menus(cx: &mut App) {
    // Right click on the Dock icon.
    cx.set_dock_menu(vec![MenuItem::action("Nuova finestra", NewWindow)]);
    let pip_in_sidebar = cx.global::<Settings>().pip_in_sidebar;
    cx.set_menus([
        Menu::new("Sail").items([
            MenuItem::action("Informazioni su Sail", About),
            MenuItem::separator(),
            MenuItem::action("Impostazioni…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Servizi", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Nascondi Sail", HideSail),
            MenuItem::action("Nascondi altre", HideOtherApps),
            MenuItem::action("Mostra tutte", ShowAllApps),
            MenuItem::separator(),
            MenuItem::action("Esci da Sail", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("Nuova finestra", NewWindow),
            MenuItem::action("Nuova finestra privata", NewPrivateWindow),
            MenuItem::action("Nuova scheda", NewTab),
            MenuItem::action("Apri indirizzo…", FocusAddress),
            MenuItem::action("Riapri scheda chiusa", ReopenClosedTab),
            MenuItem::action("Riapri finestra chiusa", ReopenClosedWindow),
            MenuItem::separator(),
            MenuItem::action("Chiudi scheda", CloseTab),
            MenuItem::action("Chiudi finestra", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Nuovo spazio", NewSpace),
            MenuItem::separator(),
            MenuItem::action("Duplica scheda", DuplicateTab),
            MenuItem::action("Salva come PDF…", SaveAsPdf),
            MenuItem::action("Condividi…", SharePage),
            MenuItem::action("Stampa…", Print),
        ]),
        Menu::new("Modifica").items([
            MenuItem::os_action("Annulla", Undo, OsAction::Undo),
            MenuItem::os_action("Ripeti", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Taglia", Cut, OsAction::Cut),
            MenuItem::os_action("Copia", Copy, OsAction::Copy),
            MenuItem::os_action("Incolla", Paste, OsAction::Paste),
            MenuItem::os_action("Seleziona tutto", SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Cerca nella pagina…", Find),
            MenuItem::action("Trova successivo", FindNext),
            MenuItem::action("Trova precedente", FindPrevious),
        ]),
        Menu::new("Vista").items([
            MenuItem::action("Ricarica", Reload),
            MenuItem::action("Ricarica senza cache", ReloadFromOrigin),
            MenuItem::action("Interrompi caricamento", StopLoading),
            MenuItem::action("Silenzia o riattiva la scheda", ToggleMute),
            MenuItem::separator(),
            MenuItem::action("Barra laterale compatta o intera", ToggleSidebar),
            MenuItem::action("Download", ShowDownloads),
            MenuItem::action("Attività", ShowActivities),
            MenuItem::action("Note", ShowNotes),
            MenuItem::action("Tempo e concentrazione", ShowTime),
            MenuItem::action("Segnalibri", ShowBookmarks),
            MenuItem::action("Cronologia", ShowHistory),
            MenuItem::action("Schede archiviate", ShowArchive),
            MenuItem::action("Esci dalla vista affiancata", EndSplit),
            MenuItem::separator(),
            MenuItem::action("Lettura semplificata", ReaderMode),
            MenuItem::action("Traduci in italiano", TranslatePage),
            MenuItem::action("Boost per questo sito…", EditBoost),
            MenuItem::action("Aggiungi al Dock come app", AddToDock),
            MenuItem::separator(),
            MenuItem::action("Dimensioni reali", ZoomReset),
            MenuItem::action("Ingrandisci", ZoomIn),
            MenuItem::action("Riduci", ZoomOut),
            MenuItem::separator(),
            MenuItem::action("Home", GoHome),
            MenuItem::action("Indietro", GoBack),
            MenuItem::action("Avanti", GoForward),
            MenuItem::separator(),
            MenuItem::action("Picture in picture", TogglePictureInPicture),
            MenuItem::action("Picture in picture nella barra laterale", ToggleSidebarPip)
                .checked(pip_in_sidebar),
            MenuItem::separator(),
            MenuItem::action("Aggiungi o togli dai preferiti", ToggleFavorite),
            MenuItem::action("Aggiungi o togli dai segnalibri", ToggleBookmark),
        ]),
        Menu::new("Sviluppo").items([
            MenuItem::action("Strumenti per sviluppatori", ShowInspector),
            MenuItem::action("Ispettore di WebKit", ShowWebKitInspector),
            MenuItem::action("Mostra sorgente della pagina", ViewSource),
            MenuItem::separator(),
            MenuItem::action("Mostra registro della memoria", ShowMemoryLog),
            MenuItem::action("Registra la memoria adesso", LogMemoryNow),
        ]),
        Menu::new("Finestra").items([
            MenuItem::action("Contrai", Minimize),
            MenuItem::separator(),
            MenuItem::action("Scheda successiva", NextTab),
            MenuItem::action("Scheda precedente", PreviousTab),
            MenuItem::separator(),
            MenuItem::action("Spazio successivo", NextSpace),
            MenuItem::action("Spazio precedente", PreviousSpace),
        ]),
    ]);
}
