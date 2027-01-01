//! Camera scanning of a pairing QR code: what a platform scanner answers and the decisions
//! around it. Messages are those of `frontend/src/components/servers/QrScanButton.tsx`.
//!
//! The scanned text carries the pairing code, so nothing here ever shows it.

use std::any::Any;
use std::fmt;

const UNSUPPORTED_MESSAGE: &str =
    "QR scanning is not supported on this device. Paste the pairing link instead.";
const DENIED_MESSAGE: &str =
    "Camera access is off. Allow it in Settings → mahcode, or paste the pairing link instead.";

/// The text of a scanned QR code. Secret: `Debug` never shows it.
pub struct ScannedText(String);

impl ScannedText {
    /// `None` for a code without text, which the scanner passes over.
    pub fn new(text: String) -> Option<Self> {
        (!text.trim().is_empty()).then_some(Self(text))
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for ScannedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScannedText(<redacted>)")
    }
}

/// Why no code was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanProblem {
    /// No camera, or one that cannot read QR codes.
    Unsupported,
    /// Camera access is denied or restricted.
    Denied,
    /// The system failed. The detail is fixed text, never anything that was scanned.
    Failed(&'static str),
}

impl ScanProblem {
    pub fn message(self) -> String {
        match self {
            Self::Unsupported => UNSUPPORTED_MESSAGE.to_owned(),
            Self::Denied => DENIED_MESSAGE.to_owned(),
            Self::Failed(detail) => format!("Could not scan: {detail}"),
        }
    }

    /// Whether `message` is the one that the system's settings can cure.
    pub fn needs_settings(message: &str) -> bool {
        message == DENIED_MESSAGE
    }
}

/// How one scan ended. A scanner reports at most one of these.
#[derive(Debug)]
pub enum ScanEvent {
    Scanned(ScannedText),
    /// The person closed the scanner. Not an error.
    Closed,
    Problem(ScanProblem),
}

/// The camera permission of the app, as `AVAuthorizationStatus` has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraAccess {
    NotAsked,
    Restricted,
    Denied,
    Allowed,
}

impl CameraAccess {
    pub fn from_status(status: isize) -> Self {
        match status {
            0 => Self::NotAsked,
            1 => Self::Restricted,
            3 => Self::Allowed,
            _ => Self::Denied,
        }
    }
}

/// What a scanner does when the person asks for a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanStart {
    Ask,
    Open,
    Stop(ScanProblem),
}

/// A device without a camera never asks for access to one.
pub fn scan_start(has_camera: bool, access: CameraAccess) -> ScanStart {
    if !has_camera {
        return ScanStart::Stop(ScanProblem::Unsupported);
    }
    match access {
        CameraAccess::NotAsked => ScanStart::Ask,
        CameraAccess::Allowed => ScanStart::Open,
        CameraAccess::Denied | CameraAccess::Restricted => ScanStart::Stop(ScanProblem::Denied),
    }
}

/// Receives the end of one scan, from any thread.
pub type ScanReport = Box<dyn FnOnce(ScanEvent) + Send>;

/// The platform's camera scanner. Only platforms that have one put it on the state.
pub trait QrScanner: Send + Sync {
    /// Starts one scan. Called on the main thread. Dropping the answer closes the scanner and
    /// releases the camera; `report` is not called after that.
    fn scan(&self, report: ScanReport) -> Box<dyn Any + Send>;

    /// Opens the app's page in the system's settings.
    fn open_settings(&self);
}
