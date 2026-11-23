//! Downloads: WebKit hands Sail a `WKDownload`; Sail picks where it goes
//! and reports how it is doing.

#![allow(unused_unsafe)]

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSData, NSError, NSString, NSURL, NSURLResponse};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};

use crate::{Sink, WebEvent};

static NEXT_DOWNLOAD: AtomicU64 = AtomicU64::new(1);

pub struct DownloadIvars {
    id: u64,
    sink: Sink,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailDownloadDelegate"]
    #[ivars = DownloadIvars]
    struct DownloadDelegate;

    unsafe impl NSObjectProtocol for DownloadDelegate {}

    unsafe impl WKDownloadDelegate for DownloadDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn decide_destination(
            &self,
            _download: &WKDownload,
            _response: &NSURLResponse,
            suggested: &NSString,
            completion: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let path = sail_core::downloads::unique_destination(
                &downloads_dir(),
                &suggested.to_string(),
                |path| path.exists(),
            );
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            (self.ivars().sink)(WebEvent::DownloadNamed {
                id: self.ivars().id,
                path,
            });
            completion.call((Retained::as_ptr(&url).cast_mut(),));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn did_finish(&self, _download: &WKDownload) {
            (self.ivars().sink)(WebEvent::DownloadFinished(self.ivars().id));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn did_fail(&self, _download: &WKDownload, _error: &NSError, _resume: Option<&NSData>) {
            (self.ivars().sink)(WebEvent::DownloadFailed(self.ivars().id));
        }
    }
);

/// A download in progress, kept alive by whoever holds it.
#[derive(Clone)]
pub struct Download {
    pub id: u64,
    download: Retained<WKDownload>,
    _delegate: Retained<DownloadDelegate>,
}

impl Download {
    /// Takes over a download WebKit just started.
    pub(crate) fn adopt(download: &WKDownload, sink: Sink) -> Self {
        let mtm = MainThreadMarker::new().expect("downloads start on the main thread");
        let id = NEXT_DOWNLOAD.fetch_add(1, Ordering::Relaxed);
        let delegate = DownloadDelegate::alloc(mtm).set_ivars(DownloadIvars { id, sink });
        let delegate: Retained<DownloadDelegate> = unsafe { msg_send![super(delegate), init] };
        unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        Self {
            id,
            download: download.retain(),
            _delegate: delegate,
        }
    }

    /// Bytes received and expected; the total is unknown (−1) for some
    /// servers.
    pub fn progress(&self) -> (i64, i64) {
        unsafe {
            let progress: *mut AnyObject = msg_send![&*self.download, progress];
            let Some(progress) = progress.as_ref() else {
                return (0, -1);
            };
            let done: i64 = msg_send![progress, completedUnitCount];
            let total: i64 = msg_send![progress, totalUnitCount];
            (done, total)
        }
    }

    pub fn cancel(&self) {
        unsafe { self.download.cancel(None) };
    }
}

impl fmt::Debug for Download {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Download").field("id", &self.id).finish()
    }
}

impl PartialEq for Download {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

pub fn downloads_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Downloads")
}
