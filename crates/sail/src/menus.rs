//! The menu bar and the keys. The keys work while a page has the keyboard
//! too: GPUI sees them before the engine, and Copy and Paste go to whoever
//! has the keyboard through the system's own editing actions.

use gpui::{Action, App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions};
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
    cx.on_action(|_: &About, _| platform::system::show_about_panel());
    cx.on_action(|_: &ShowMemoryLog, _| crate::memory_log::show());
    cx.on_action(|_: &LogMemoryNow, cx| crate::memory_log::sample_now(cx));
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });

    // `secondary` is ⌘ on the Mac and Ctrl on Windows; ⌘H, ⌥⌘H and ⌘M are
    // the Mac's own.
    let keys = [
        key("secondary-q", Quit, cx),
        key("secondary-,", OpenSettings, cx),
        KeyBinding::new("cmd-h", HideSail, None),
        KeyBinding::new("cmd-alt-h", HideOtherApps, None),
        KeyBinding::new("cmd-m", Minimize, None),
        key("secondary-n", NewWindow, cx),
        key("secondary-alt-n", NewPrivateWindow, cx),
        key("secondary-shift-w", CloseWindow, cx),
        key("secondary-t", NewTab, cx),
        key("secondary-w", CloseTab, cx),
        key("secondary-l", FocusAddress, cx),
        key("secondary-r", Reload, cx),
        key("secondary-[", GoBack, cx),
        key("secondary-]", GoForward, cx),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        key("secondary-shift-]", NextTab, cx),
        key("secondary-shift-[", PreviousTab, cx),
        key("secondary-shift-p", TogglePictureInPicture, cx),
        key("secondary-d", ToggleFavorite, cx),
        key("secondary-shift-n", NewSpace, cx),
        key("secondary-alt-right", NextSpace, cx),
        key("secondary-alt-left", PreviousSpace, cx),
        key("secondary-shift-t", ReopenClosedTab, cx),
        key("secondary-f", Find, cx),
        key("secondary-s", ToggleSidebar, cx),
        key("secondary-shift-j", ShowDownloads, cx),
        key("secondary-shift-h", GoHome, cx),
        key("secondary-shift-k", ShowActivities, cx),
        key("secondary-shift-e", ShowNotes, cx),
        key("secondary-shift-u", ShowTime, cx),
        key("secondary-shift-b", ShowBookmarks, cx),
        key("secondary-shift-d", ToggleBookmark, cx),
        key("secondary-y", ShowHistory, cx),
        key("secondary-g", FindNext, cx),
        key("secondary-shift-g", FindPrevious, cx),
        key("secondary-p", Print, cx),
        // ⌘+ is its own key on an Italian keyboard, ⌘= on an American one.
        key("secondary-+", ZoomIn, cx),
        key("secondary-=", ZoomIn, cx),
        key("secondary-shift-=", ZoomIn, cx),
        key("secondary--", ZoomOut, cx),
        key("secondary-0", ZoomReset, cx),
        key("secondary-shift-r", ReloadFromOrigin, cx),
        key("secondary-alt-r", ReaderMode, cx),
        key("secondary-alt-shift-t", ReopenClosedWindow, cx),
        key("secondary-.", StopLoading, cx),
        key("secondary-shift-m", ToggleMute, cx),
        key("secondary-alt-i", ShowInspector, cx),
        key("secondary-alt-u", ViewSource, cx),
        key("secondary-1", SelectTabNumber(1), cx),
        key("secondary-2", SelectTabNumber(2), cx),
        key("secondary-3", SelectTabNumber(3), cx),
        key("secondary-4", SelectTabNumber(4), cx),
        key("secondary-5", SelectTabNumber(5), cx),
        key("secondary-6", SelectTabNumber(6), cx),
        key("secondary-7", SelectTabNumber(7), cx),
        key("secondary-8", SelectTabNumber(8), cx),
        key("secondary-9", SelectTabNumber(9), cx),
        // In the address bar: move through the suggestions, or give up.
        KeyBinding::new("up", SuggestionUp, Some("Input")),
        KeyBinding::new("down", SuggestionDown, Some("Input")),
        KeyBinding::new("escape", AddressEscape, Some("Input")),
    ];
    cx.bind_keys(keys);
    if platform::keys::BROWSER_KEYS {
        cx.bind_keys([
            KeyBinding::new("f5", Reload, None),
            KeyBinding::new("ctrl-f5", ReloadFromOrigin, None),
            KeyBinding::new("alt-left", GoBack, None),
            KeyBinding::new("alt-right", GoForward, None),
        ]);
    }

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
            MenuItem::action(platform::system::ADD_SITE_APP, AddToDock),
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
            MenuItem::action(format!("Ispettore di {}", platform::system::ENGINE), ShowWebKitInspector),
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

/// A shortcut whose `secondary` key is ⌘ on the Mac and Ctrl on Windows.
fn key<A: Action>(keys: &str, action: A, cx: &App) -> KeyBinding {
    KeyBinding::load(keys, Box::new(action), None, false, None, cx).expect("a valid shortcut")
}
