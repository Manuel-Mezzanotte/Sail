//! An extension talking to an app of the Mac (`runtime.sendNativeMessage`,
//! `runtime.connectNative`). WebKit hands the message to Sail; Sail starts
//! the program the app registered for Chrome ([`sail_core::native_messaging`])
//! and passes the messages both ways, as Chrome does. The programs run in
//! threads of their own; what reaches WebKit goes back to the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::Message;
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSJSONReadingOptions, NSJSONSerialization, NSJSONWritingOptions, NSLocalizedDescriptionKey,
    NSString,
};
use objc2_web_kit::WKWebExtensionMessagePort;
use sail_core::native_messaging as native;

/// How long an app has to answer a single message.
const ANSWER_WAIT: Duration = Duration::from_secs(30);
/// A program killed this soon, before a word, is one macOS would not let
/// Sail start: it lets only some browsers start it (a launch constraint).
const REFUSED_WITHIN: Duration = Duration::from_secs(3);
/// The programs macOS refused, in Sail's data folder.
const REFUSED_FILE: &str = "native-refused";

type Reply = RcBlock<dyn Fn(*mut AnyObject, *mut NSError)>;
type Gone = RcBlock<dyn Fn(*mut NSError)>;

/// A connection open between an extension and an app's program.
struct Connection {
    port: Retained<WKWebExtensionMessagePort>,
    to_app: Option<ChildStdin>,
    program: Arc<Mutex<Child>>,
    /// Sail ended the program itself: its end is no refusal.
    closed: Arc<AtomicBool>,
    /// Kept alive while the port is: WebKit copies them, Sail holds them.
    _handlers: (Reply, Gone),
}

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static REPLIES: RefCell<HashMap<u64, Reply>> = RefCell::default();
    static CONNECTIONS: RefCell<HashMap<u64, Connection>> = RefCell::default();
    /// Sail's own folder of hosts' manifests, beside Chrome's.
    static SAIL_FOLDER: RefCell<PathBuf> = RefCell::default();
    /// What went wrong with an extension's app, by extension.
    static WARNINGS: RefCell<HashMap<String, String>> = RefCell::default();
}

/// What went wrong with the app an extension talks to, for the settings.
pub fn warning(extension: &str) -> Option<String> {
    WARNINGS.with_borrow(|warnings| warnings.get(extension).cloned())
}

fn refused_file() -> PathBuf {
    SAIL_FOLDER.with_borrow(|folder| folder.join(REFUSED_FILE))
}

fn refusal(program: &std::path::Path) -> String {
    format!(
        "macOS non lascia che Sail avvii «{}», l'app con cui l'estensione deve parlare: lo permette solo ad alcuni browser.",
        native::app_name(program)
    )
}

/// The refusal, if macOS refused this program before (in this version):
/// Sail does not start it again, and the settings say why.
fn refused_before(host: &native::Host, extension: &str) -> Option<String> {
    let stamp = native::stamp(&host.path)?;
    let list = std::fs::read_to_string(refused_file()).unwrap_or_default();
    if !native::is_refused(&list, &host.path, &stamp) {
        return None;
    }
    let text = refusal(&host.path);
    WARNINGS.with_borrow_mut(|warnings| warnings.insert(extension.to_string(), text.clone()));
    Some(text)
}

/// macOS has just refused the program: Sail remembers it, never starts it
/// again (until it changes), and tells the user once.
fn refused_now(program: PathBuf, extension: String) {
    if let Some(stamp) = native::stamp(&program) {
        let file = refused_file();
        let list = std::fs::read_to_string(&file).unwrap_or_default();
        if !native::is_refused(&list, &program, &stamp) {
            let _ = std::fs::write(&file, native::with_refused(&list, &program, &stamp));
        }
    }
    let text = refusal(&program);
    eprintln!("sail: native: {text}");
    let first = WARNINGS.with_borrow_mut(|warnings| warnings.insert(extension.clone(), text.clone()).is_none());
    super::changed(&extension);
    if first {
        super::warn_user(&extension, &text);
    }
}

/// Whether the program ended as it started, killed by macOS.
fn killed_at_start(program: &Mutex<Child>, started: Instant) -> bool {
    if started.elapsed() > REFUSED_WITHIN {
        return false;
    }
    for _ in 0..10 {
        let status = match program.lock() {
            Ok(mut program) => program.try_wait(),
            Err(_) => return false,
        };
        match status {
            Ok(Some(status)) => return status.signal() == Some(9),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
    false
}

/// Why a program gave no answer.
enum Failure {
    Said(String),
    /// macOS killed it as it started.
    Refused,
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self::Said(text)
    }
}

impl From<&str> for Failure {
    fn from(text: &str) -> Self {
        Self::Said(text.to_string())
    }
}

/// Where Sail keeps its data: its own `NativeMessagingHosts` folder is
/// looked in too.
pub fn set_data_folder(folder: PathBuf) {
    SAIL_FOLDER.with_borrow_mut(|kept| *kept = folder);
}

fn folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    SAIL_FOLDER.with_borrow(|sail| manifest_folders(&home, sail))
}

/// The folders where the apps put their hosts' manifests: Chrome's first,
/// then the other browsers' made of Chromium, then Sail's own; the user's
/// before the whole Mac's.
fn manifest_folders(home: &Path, sail_data: &Path) -> Vec<PathBuf> {
    let support = home.join("Library/Application Support");
    let mut folders: Vec<PathBuf> = [
        "Google/Chrome",
        "Google/Chrome Beta",
        "Google/Chrome Canary",
        "Chromium",
        "BraveSoftware/Brave-Browser",
        "Microsoft Edge",
        "Vivaldi",
        "Arc/User Data",
    ]
    .iter()
    .map(|browser| support.join(browser).join("NativeMessagingHosts"))
    .collect();
    folders.push(sail_data.join("NativeMessagingHosts"));
    folders.push(PathBuf::from("/Library/Google/Chrome/NativeMessagingHosts"));
    folders.push(PathBuf::from("/Library/Application Support/Chromium/NativeMessagingHosts"));
    folders
}

fn next_id() -> u64 {
    NEXT.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    })
}

/// An error WebKit gives the extension, in words.
fn error(text: &str) -> Retained<NSError> {
    let words = NSString::from_str(text);
    let key: &NSString = unsafe { NSLocalizedDescriptionKey };
    let info: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&[key], &[words.as_ref()]);
    unsafe { NSError::errorWithDomain_code_userInfo(&NSString::from_str("Sail"), 1, Some(&info)) }
}

fn to_json(message: &AnyObject) -> Result<Vec<u8>, String> {
    unsafe { NSJSONSerialization::dataWithJSONObject_options_error(message, NSJSONWritingOptions::FragmentsAllowed) }
        .map(|data| data.to_vec())
        .map_err(|_| "Il messaggio non si può scrivere in JSON.".to_string())
}

fn from_json(json: &[u8]) -> Result<Retained<AnyObject>, String> {
    let data = NSData::with_bytes(json);
    unsafe { NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions::FragmentsAllowed) }
        .map_err(|_| "L'app ha risposto con qualcosa che non è JSON.".to_string())
}

/// Starts the app's program for an extension, with its origin, as Chrome.
fn start(host: &native::Host, extension: &str) -> Result<Child, String> {
    let mut command = Command::new(&host.path);
    command.arg(native::origin(extension)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(folder) = host.path.parent() {
        command.current_dir(folder);
    }
    command.spawn().map_err(|_| format!("Il programma dell'app «{}» non parte.", host.name))
}

// MARK: One message

/// `runtime.sendNativeMessage`: the program started, one message in, one
/// answer out, the program ended.
pub fn send(message: &AnyObject, application: Option<&NSString>, extension: &str, reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>) {
    let reply = reply.copy();
    let refuse = |text: &str| {
        eprintln!("sail: native message: {text}");
        let error = error(text);
        reply.call((null_mut(), Retained::as_ptr(&error).cast_mut()));
    };
    let name = application.map(|name| name.to_string()).unwrap_or_default();
    let json = match to_json(message) {
        Ok(json) => json,
        Err(text) => return refuse(&text),
    };
    let host = match native::find_host(&name, extension, &folders()) {
        Ok(host) => host,
        Err(text) => return refuse(&text),
    };
    if let Some(text) = refused_before(&host, extension) {
        return refuse(&text);
    }
    let id = next_id();
    REPLIES.with_borrow_mut(|replies| replies.insert(id, reply.clone()));
    let extension = extension.to_string();
    std::thread::spawn(move || {
        let outcome = ask_once(&host, &extension, &json);
        DispatchQueue::main().exec_async(move || answer(id, outcome, host.path, extension));
    });
}

fn ask_once(host: &native::Host, extension: &str, json: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut program = start(host, extension)?;
    let started = Instant::now();
    let mut to_app = program.stdin.take();
    let mut from_app = program.stdout.take().ok_or("L'app non risponde.")?;
    if let Some(to_app) = to_app.as_mut() {
        native::write_message(to_app, json).map_err(|_| "L'app non ha ricevuto il messaggio.".to_string())?;
    }
    // A program that never answers is ended after a while.
    let program = Arc::new(Mutex::new(program));
    let answered = Arc::new(AtomicBool::new(false));
    {
        let (program, answered) = (program.clone(), answered.clone());
        std::thread::spawn(move || {
            std::thread::sleep(ANSWER_WAIT);
            if !answered.load(Ordering::SeqCst)
                && let Ok(mut program) = program.lock()
            {
                let _ = program.kill();
            }
        });
    }
    let answer = native::read_message(&mut from_app);
    answered.store(true, Ordering::SeqCst);
    let refused = matches!(answer, Ok(None)) && killed_at_start(&program, started);
    drop(to_app);
    if let Ok(mut program) = program.lock() {
        let _ = program.kill();
        let _ = program.wait();
    }
    match answer {
        _ if refused => Err(Failure::Refused),
        Ok(Some(json)) => Ok(json),
        Ok(None) => Err("L'app non ha risposto.".into()),
        Err(_) => Err("La risposta dell'app non si legge.".into()),
    }
}

fn answer(id: u64, outcome: Result<Vec<u8>, Failure>, program: PathBuf, extension: String) {
    let Some(reply) = REPLIES.with_borrow_mut(|replies| replies.remove(&id)) else { return };
    let outcome = outcome.map_err(|failure| match failure {
        Failure::Said(text) => text,
        Failure::Refused => {
            let text = refusal(&program);
            refused_now(program, extension);
            text
        }
    });
    match outcome.and_then(|json| from_json(&json)) {
        Ok(object) => reply.call((Retained::as_ptr(&object).cast_mut(), null_mut())),
        Err(text) => {
            eprintln!("sail: native message: {text}");
            let error = error(&text);
            reply.call((null_mut(), Retained::as_ptr(&error).cast_mut()));
        }
    }
}

// MARK: A connection

/// `runtime.connectNative`: the program stays on while the port is open,
/// and messages go both ways.
pub fn connect(port: &WKWebExtensionMessagePort, extension: &str, completion: &DynBlock<dyn Fn(*mut NSError)>) {
    let refuse = |text: &str| {
        eprintln!("sail: native connection: {text}");
        let error = error(text);
        completion.call((Retained::as_ptr(&error).cast_mut(),));
    };
    let name = unsafe { port.applicationIdentifier() }.map(|name| name.to_string()).unwrap_or_default();
    let host = match native::find_host(&name, extension, &folders()) {
        Ok(host) => host,
        Err(text) => return refuse(&text),
    };
    if let Some(text) = refused_before(&host, extension) {
        return refuse(&text);
    }
    let mut program = match start(&host, extension) {
        Ok(program) => program,
        Err(text) => return refuse(&text),
    };
    let started = Instant::now();
    let to_app = program.stdin.take();
    let Some(mut from_app) = program.stdout.take() else { return refuse("L'app non risponde.") };
    let id = next_id();
    // From the extension to the app.
    let to_program = RcBlock::new(move |message: *mut AnyObject, _error: *mut NSError| {
        let Some(message) = (unsafe { message.as_ref() }) else { return };
        let Ok(json) = to_json(message) else { return };
        let failed = CONNECTIONS.with_borrow_mut(|connections| {
            connections
                .get_mut(&id)
                .and_then(|connection| connection.to_app.as_mut())
                .is_some_and(|to_app| native::write_message(to_app, &json).is_err())
        });
        if failed {
            ended(id, "L'app ha chiuso la connessione.");
        }
    });
    let gone = RcBlock::new(move |_error: *mut NSError| close(id));
    unsafe {
        port.setMessageHandler(Some(&to_program));
        port.setDisconnectHandler(Some(&gone));
    }
    let program = Arc::new(Mutex::new(program));
    let closed = Arc::new(AtomicBool::new(false));
    CONNECTIONS.with_borrow_mut(|connections| {
        let connection = Connection {
            port: port.retain(),
            to_app,
            program: program.clone(),
            closed: closed.clone(),
            _handlers: (to_program, gone),
        };
        connections.insert(id, connection)
    });
    // From the app to the extension.
    let (path, extension) = (host.path, extension.to_string());
    std::thread::spawn(move || {
        let mut heard = false;
        loop {
            match native::read_message(&mut from_app) {
                Ok(Some(json)) => {
                    heard = true;
                    DispatchQueue::main().exec_async(move || deliver(id, json));
                }
                _ => {
                    let refused = !heard && !closed.load(Ordering::SeqCst) && killed_at_start(&program, started);
                    DispatchQueue::main().exec_async(move || {
                        if refused {
                            let text = refusal(&path);
                            refused_now(path, extension);
                            ended(id, &text);
                        } else {
                            ended(id, "L'app ha chiuso la connessione.");
                        }
                    });
                    break;
                }
            }
        }
    });
    completion.call((null_mut(),));
}

fn deliver(id: u64, json: Vec<u8>) {
    let Some(port) = CONNECTIONS.with_borrow(|connections| connections.get(&id).map(|connection| connection.port.clone())) else { return };
    match from_json(&json) {
        Ok(message) => unsafe { port.sendMessage_completionHandler(Some(&message), None) },
        Err(text) => eprintln!("sail: native connection: {text}"),
    }
}

/// The app closed its side: the extension's port is told why.
fn ended(id: u64, why: &str) {
    let Some(connection) = CONNECTIONS.with_borrow_mut(|connections| connections.remove(&id)) else { return };
    stop(&connection);
    unsafe { connection.port.disconnectWithError(Some(&error(why))) };
}

/// The extension closed its port: the app's program ends.
fn close(id: u64) {
    if let Some(connection) = CONNECTIONS.with_borrow_mut(|connections| connections.remove(&id)) {
        stop(&connection);
    }
}

fn stop(connection: &Connection) {
    connection.closed.store(true, Ordering::SeqCst);
    let program = connection.program.clone();
    // Its input closes first, as Chrome does; then it is ended.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(mut program) = program.lock() {
            let _ = program.kill();
            let _ = program.wait();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromes_folders_come_first() {
        let folders = manifest_folders(Path::new("/Users/x"), Path::new("/Users/x/sail"));
        assert_eq!(folders[0], PathBuf::from("/Users/x/Library/Application Support/Google/Chrome/NativeMessagingHosts"));
        assert!(folders.contains(&PathBuf::from("/Users/x/sail/NativeMessagingHosts")));
    }
}
