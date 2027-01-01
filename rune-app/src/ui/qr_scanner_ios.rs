//! iPhone and iPad: the camera scanner of [`QrScanner`]. A view controller of the app's own,
//! full screen over Rune's view, with the camera picture and a Close button.
//!
//! Everything of UIKit happens on the main thread; starting and stopping the capture session
//! happens on a queue of its own, as Apple asks. The camera is held only while the view is up.

#![allow(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use rune_objc::{
    AnyObject, BOOL, CGRect, Class, ClassBuilder, Imp, NO, RcBlock, Retained, Sel, YES,
    autoreleasepool, class, from_objc_bool, lookup_class, msg_send, msg_send_super, sel,
};

use crate::model::qr_scan::{
    CameraAccess, QrScanner, ScanEvent, ScanProblem, ScanReport, ScanStart, ScannedText, scan_start,
};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: *mut AnyObject;
    static AVMetadataObjectTypeQRCode: *mut AnyObject;
    static AVLayerVideoGravityResizeAspectFill: *mut AnyObject;
}

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {
    static UIApplicationOpenSettingsURLString: *mut AnyObject;
}

unsafe extern "C" {
    static _dispatch_main_q: u8;
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn dispatch_async(queue: *const c_void, block: *const c_void);
}

const OPEN_FAILED: ScanProblem = ScanProblem::Failed("the camera could not be opened");
/// `UIModalPresentationOverFullScreen`: Rune's view stays in the window, so it keeps running.
const OVER_FULL_SCREEN: isize = 5;
/// `UIControlEventTouchUpInside`.
const TOUCH_UP_INSIDE: usize = 1 << 6;

struct Camera {
    controller: Retained<AnyObject>,
    session: Retained<AnyObject>,
    output: Retained<AnyObject>,
    preview: Retained<AnyObject>,
}

/// The one scan in progress. `camera` is `None` while the system still asks for permission.
struct Active {
    id: u64,
    report: ScanReport,
    camera: Option<Camera>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
}

pub struct IosScanner;

/// Closes the scan it was made for, if that one is still in progress.
struct Open(u64);

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(camera) = take(Some(self.0)).and_then(|active| active.camera) {
            close(camera);
        }
    }
}

impl QrScanner for IosScanner {
    fn scan(&self, report: ScanReport) -> Box<dyn Any + Send> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Some(camera) = take(None).and_then(|active| active.camera) {
            close(camera);
        }
        ACTIVE.with_borrow_mut(|active| {
            *active = Some(Active {
                id,
                report,
                camera: None,
            });
        });
        autoreleasepool(|| begin(id));
        Box::new(Open(id))
    }

    fn open_settings(&self) {
        // SAFETY: called on the main thread; the classes and the constant are UIKit's and
        // Foundation's, and a null completion handler is allowed.
        autoreleasepool(|| unsafe {
            let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
            let url: *mut AnyObject =
                msg_send![class!(NSURL), URLWithString: UIApplicationOpenSettingsURLString];
            if app.is_null() || url.is_null() {
                return;
            }
            let options: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let _: () = msg_send![
                app,
                openURL: url,
                options: options,
                completionHandler: ptr::null::<AnyObject>()
            ];
        });
    }
}

/// Takes the scan in progress: the one with `id`, or whichever there is.
fn take(id: Option<u64>) -> Option<Active> {
    ACTIVE
        .try_with(|active| {
            let mut active = active.borrow_mut();
            let wanted = active
                .as_ref()
                .is_some_and(|a| id.is_none_or(|id| a.id == id));
            if wanted { active.take() } else { None }
        })
        .ok()
        .flatten()
}

fn is_active(id: u64) -> bool {
    ACTIVE.with_borrow(|active| active.as_ref().is_some_and(|a| a.id == id))
}

/// The scan whose view `controller` is.
fn scan_of(controller: *mut AnyObject) -> Option<(u64, Retained<AnyObject>)> {
    ACTIVE.with_borrow(|active| {
        let active = active.as_ref()?;
        let camera = active.camera.as_ref()?;
        (camera.controller.as_ptr() == controller).then(|| (active.id, camera.preview.clone()))
    })
}

/// Ends scan `id`: closes the camera, then reports. A scan that is no longer there says nothing.
fn finish(id: u64, event: ScanEvent) {
    let Some(active) = take(Some(id)) else {
        return;
    };
    if let Some(camera) = active.camera {
        close(camera);
    }
    (active.report)(event);
}

fn on_queue(queue: *const c_void, work: impl Fn() + 'static) {
    let block = RcBlock::new(work);
    // SAFETY: `queue` lives as long as the process and `dispatch_async` copies the block.
    unsafe { dispatch_async(queue, block.as_ptr().cast_const().cast()) };
}

fn main_queue() -> *const c_void {
    (&raw const _dispatch_main_q).cast()
}

fn capture_queue() -> *const c_void {
    static QUEUE: OnceLock<usize> = OnceLock::new();
    // SAFETY: the label is NUL terminated; a null attribute makes a serial queue.
    let queue = *QUEUE.get_or_init(|| unsafe {
        dispatch_queue_create(c"dev.mahcode.qr-capture".as_ptr(), ptr::null()).expose_provenance()
    });
    ptr::with_exposed_provenance(queue)
}

fn video_device() -> Option<*mut AnyObject> {
    let class = lookup_class(c"AVCaptureDevice")?;
    // SAFETY: a thread safe class method; the answer is null or a device.
    let device: *mut AnyObject =
        unsafe { msg_send![class, defaultDeviceWithMediaType: AVMediaTypeVideo] };
    (!device.is_null()).then_some(device)
}

fn begin(id: u64) {
    let Some(class) = lookup_class(c"AVCaptureDevice") else {
        finish(id, ScanEvent::Problem(ScanProblem::Unsupported));
        return;
    };
    // SAFETY: a thread safe class method that answers an `AVAuthorizationStatus`.
    let status: isize =
        unsafe { msg_send![class, authorizationStatusForMediaType: AVMediaTypeVideo] };
    match scan_start(video_device().is_some(), CameraAccess::from_status(status)) {
        ScanStart::Stop(problem) => finish(id, ScanEvent::Problem(problem)),
        ScanStart::Open => show(id),
        ScanStart::Ask => {
            let answered = RcBlock::new(move |granted: BOOL| {
                let granted = from_objc_bool(granted);
                // The answer comes on a thread of the system's.
                on_queue(main_queue(), move || {
                    if granted {
                        autoreleasepool(|| show(id));
                    } else {
                        finish(id, ScanEvent::Problem(ScanProblem::Denied));
                    }
                });
            });
            // SAFETY: the class method copies the block and calls it once.
            unsafe {
                let _: () = msg_send![
                    class,
                    requestAccessForMediaType: AVMediaTypeVideo,
                    completionHandler: answered.as_ptr()
                ];
            }
        }
    }
}

fn show(id: u64) {
    if !is_active(id) {
        return;
    }
    if let Err(problem) = present(id) {
        finish(id, ScanEvent::Problem(problem));
    }
}

unsafe fn new_object(name: &CStr) -> Option<Retained<AnyObject>> {
    let class = lookup_class(name)?;
    // SAFETY: `+new` answers null or an object that the caller owns.
    unsafe {
        let object: *mut AnyObject = msg_send![class, new];
        Retained::from_retained(object)
    }
}

/// The camera, ready to run, reporting to `delegate` on the main thread.
unsafe fn capture(
    delegate: &Retained<AnyObject>,
) -> Result<(Retained<AnyObject>, Retained<AnyObject>), ScanProblem> {
    let device = video_device().ok_or(ScanProblem::Unsupported)?;
    // SAFETY: the messages match `AVCaptureSession`, its device input and metadata output; the
    // object types are set only once the output belongs to the session and offers QR codes,
    // which is when the setter does not throw.
    unsafe {
        let session = new_object(c"AVCaptureSession").ok_or(OPEN_FAILED)?;
        let input_class = lookup_class(c"AVCaptureDeviceInput").ok_or(OPEN_FAILED)?;
        let input: *mut AnyObject = msg_send![
            input_class,
            deviceInputWithDevice: device,
            error: ptr::null_mut::<*mut AnyObject>()
        ];
        if input.is_null() {
            return Err(OPEN_FAILED);
        }
        let fits: BOOL = msg_send![&*session, canAddInput: input];
        if !from_objc_bool(fits) {
            return Err(OPEN_FAILED);
        }
        let _: () = msg_send![&*session, addInput: input];

        let output = new_object(c"AVCaptureMetadataOutput").ok_or(OPEN_FAILED)?;
        let fits: BOOL = msg_send![&*session, canAddOutput: output.as_ptr()];
        if !from_objc_bool(fits) {
            return Err(OPEN_FAILED);
        }
        let _: () = msg_send![&*session, addOutput: output.as_ptr()];
        let offered: *mut AnyObject = msg_send![&*output, availableMetadataObjectTypes];
        let reads_qr: BOOL = msg_send![offered, containsObject: AVMetadataObjectTypeQRCode];
        if !from_objc_bool(reads_qr) {
            return Err(ScanProblem::Unsupported);
        }
        let wanted: *mut AnyObject =
            msg_send![class!(NSArray), arrayWithObject: AVMetadataObjectTypeQRCode];
        let _: () = msg_send![&*output, setMetadataObjectTypes: wanted];
        let _: () = msg_send![
            &*output,
            setMetadataObjectsDelegate: delegate.as_ptr(),
            queue: main_queue()
        ];
        Ok((session, output))
    }
}

unsafe fn add_close_button(view: *mut AnyObject, target: &Retained<AnyObject>) {
    // SAFETY: main thread; the messages match `UIButton`, `UIColor` and layout anchors of the
    // iOS 15 SDK, and the button is in the view before its constraints are turned on.
    unsafe {
        let button: *mut AnyObject = msg_send![class!(UIButton), buttonWithType: 1isize];
        let white: *mut AnyObject = msg_send![class!(UIColor), whiteColor];
        let black: *mut AnyObject = msg_send![class!(UIColor), blackColor];
        let shade: *mut AnyObject = msg_send![black, colorWithAlphaComponent: 0.65f64];
        let title: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: c"Close".as_ptr()];
        let _: () = msg_send![button, setTitle: title, forState: 0usize];
        let _: () = msg_send![button, setTitleColor: white, forState: 0usize];
        let _: () = msg_send![button, setBackgroundColor: shade];
        let label: *mut AnyObject = msg_send![button, titleLabel];
        let font: *mut AnyObject = msg_send![class!(UIFont), boldSystemFontOfSize: 17.0f64];
        let _: () = msg_send![label, setFont: font];
        let layer: *mut AnyObject = msg_send![button, layer];
        let _: () = msg_send![layer, setCornerRadius: 22.0f64];
        let _: () = msg_send![
            button,
            addTarget: target.as_ptr(),
            action: sel!(closePressed:),
            forControlEvents: TOUCH_UP_INSIDE
        ];
        let _: () = msg_send![button, setTranslatesAutoresizingMaskIntoConstraints: NO];
        let _: () = msg_send![view, addSubview: button];

        let guide: *mut AnyObject = msg_send![view, safeAreaLayoutGuide];
        let top: *mut AnyObject = msg_send![button, topAnchor];
        let guide_top: *mut AnyObject = msg_send![guide, topAnchor];
        let leading: *mut AnyObject = msg_send![button, leadingAnchor];
        let guide_leading: *mut AnyObject = msg_send![guide, leadingAnchor];
        let width: *mut AnyObject = msg_send![button, widthAnchor];
        let height: *mut AnyObject = msg_send![button, heightAnchor];
        let constraints: [*mut AnyObject; 4] = [
            msg_send![top, constraintEqualToAnchor: guide_top, constant: 12.0f64],
            msg_send![leading, constraintEqualToAnchor: guide_leading, constant: 16.0f64],
            msg_send![width, constraintEqualToConstant: 96.0f64],
            msg_send![height, constraintEqualToConstant: 44.0f64],
        ];
        for constraint in constraints {
            let _: () = msg_send![constraint, setActive: YES];
        }
    }
}

/// The window on screen and the controller on top of it.
unsafe fn presenter() -> Option<(*mut AnyObject, *mut AnyObject)> {
    let scene_class = lookup_class(c"UIWindowScene")?;
    // SAFETY: main thread; the scenes, windows and controllers are UIKit's and alive for the
    // length of this call.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scenes: *mut AnyObject = msg_send![scenes, allObjects];
        let count: usize = msg_send![scenes, count];
        let mut found: Option<(*mut AnyObject, *mut AnyObject)> = None;
        for i in 0..count {
            let scene: *mut AnyObject = msg_send![scenes, objectAtIndex: i];
            let is_window_scene: BOOL = msg_send![scene, isKindOfClass: ptr::from_ref(scene_class)];
            if !from_objc_bool(is_window_scene) {
                continue;
            }
            let windows: *mut AnyObject = msg_send![scene, windows];
            let windows_count: usize = msg_send![windows, count];
            for j in 0..windows_count {
                let window: *mut AnyObject = msg_send![windows, objectAtIndex: j];
                let hidden: BOOL = msg_send![window, isHidden];
                let root: *mut AnyObject = msg_send![window, rootViewController];
                if from_objc_bool(hidden) || root.is_null() {
                    continue;
                }
                let key: BOOL = msg_send![window, isKeyWindow];
                if found.is_none() || from_objc_bool(key) {
                    found = Some((window, root));
                }
            }
        }
        let (window, mut top) = found?;
        loop {
            let above: *mut AnyObject = msg_send![top, presentedViewController];
            if above.is_null() {
                break;
            }
            let leaving: BOOL = msg_send![above, isBeingDismissed];
            if from_objc_bool(leaving) {
                break;
            }
            top = above;
        }
        Some((window, top))
    }
}

fn present(id: u64) -> Result<(), ScanProblem> {
    // SAFETY: main thread; the controller is our own subclass of `UIViewController`.
    unsafe {
        let class = controller_class().ok_or(OPEN_FAILED)?;
        let controller: *mut AnyObject = msg_send![class, new];
        let controller = Retained::from_retained(controller).ok_or(OPEN_FAILED)?;
        let (window, top) = presenter().ok_or(OPEN_FAILED)?;
        let (session, output) = capture(&controller)?;

        let view: *mut AnyObject = msg_send![&*controller, view];
        let black: *mut AnyObject = msg_send![class!(UIColor), blackColor];
        let _: () = msg_send![view, setBackgroundColor: black];
        let preview_class = lookup_class(c"AVCaptureVideoPreviewLayer").ok_or(OPEN_FAILED)?;
        let preview: *mut AnyObject = msg_send![preview_class, layerWithSession: session.as_ptr()];
        let preview = Retained::retain_raw(preview).ok_or(OPEN_FAILED)?;
        let _: () = msg_send![&*preview, setVideoGravity: AVLayerVideoGravityResizeAspectFill];
        let bounds: CGRect = msg_send![view, bounds];
        let _: () = msg_send![&*preview, setFrame: bounds];
        let layer: *mut AnyObject = msg_send![view, layer];
        let _: () = msg_send![layer, addSublayer: preview.as_ptr()];
        add_close_button(view, &controller);

        ACTIVE.with_borrow_mut(|active| {
            if let Some(active) = active.as_mut().filter(|a| a.id == id) {
                active.camera = Some(Camera {
                    controller: controller.clone(),
                    session: session.clone(),
                    output,
                    preview,
                });
            }
        });

        // A keyboard would stay over the camera.
        let _: BOOL = msg_send![window, endEditing: YES];
        let _: () = msg_send![&*controller, setModalPresentationStyle: OVER_FULL_SCREEN];
        let shown_controller = controller.clone();
        // The session starts once the view is up, so that no code is read while UIKit would
        // still ignore the request to take the view away again.
        let shown = RcBlock::new(move || {
            if is_active(id) {
                let session = session.clone();
                on_queue(capture_queue(), move || {
                    let _: () = msg_send![&*session, startRunning];
                });
            } else {
                dismiss(&shown_controller);
            }
        });
        let _: () = msg_send![
            top,
            presentViewController: controller.as_ptr(),
            animated: YES,
            completion: shown.as_ptr()
        ];
    }
    Ok(())
}

fn dismiss(controller: &Retained<AnyObject>) {
    // SAFETY: main thread; the controller is alive, and one that is not presented is left alone.
    unsafe {
        let presenting: *mut AnyObject = msg_send![&**controller, presentingViewController];
        if !presenting.is_null() {
            let _: () = msg_send![
                &**controller,
                dismissViewControllerAnimated: YES,
                completion: ptr::null::<AnyObject>()
            ];
        }
    }
}

/// Stops reading, takes the view away and stops the camera off the main thread. The session is
/// released once it has stopped.
fn close(camera: Camera) {
    // SAFETY: main thread; a null delegate and queue end the callbacks.
    unsafe {
        let _: () = msg_send![
            &*camera.output,
            setMetadataObjectsDelegate: ptr::null::<AnyObject>(),
            queue: ptr::null::<c_void>()
        ];
    }
    dismiss(&camera.controller);
    let session = camera.session;
    on_queue(capture_queue(), move || {
        // SAFETY: stopping a session that does not run does nothing.
        unsafe {
            let _: () = msg_send![&*session, stopRunning];
        }
    });
}

/// The text of the first code among `objects` that has one.
unsafe fn first_text(objects: *mut AnyObject) -> Option<ScannedText> {
    let code_class = lookup_class(c"AVMetadataMachineReadableCodeObject")?;
    // SAFETY: `objects` is the live array of metadata objects that the output passes, and
    // `stringValue` is null or a string whose bytes are copied at once.
    unsafe {
        if objects.is_null() {
            return None;
        }
        let count: usize = msg_send![objects, count];
        (0..count).find_map(|i| {
            let object: *mut AnyObject = msg_send![objects, objectAtIndex: i];
            let is_code: BOOL = msg_send![object, isKindOfClass: ptr::from_ref(code_class)];
            if !from_objc_bool(is_code) {
                return None;
            }
            let value: *mut AnyObject = msg_send![object, stringValue];
            if value.is_null() {
                return None;
            }
            let bytes: *const c_char = msg_send![value, UTF8String];
            if bytes.is_null() {
                return None;
            }
            ScannedText::new(CStr::from_ptr(bytes).to_string_lossy().into_owned())
        })
    }
}

/// A panic must not unwind into the system.
fn guard(work: impl FnOnce()) {
    let _ = catch_unwind(AssertUnwindSafe(work));
}

unsafe extern "C-unwind" fn did_output(
    this: *mut AnyObject,
    _cmd: Sel,
    _output: *mut AnyObject,
    objects: *mut AnyObject,
    _connection: *mut AnyObject,
) {
    guard(|| {
        autoreleasepool(|| {
            let Some((id, _)) = scan_of(this) else {
                return;
            };
            // SAFETY: the output passes its array of metadata objects.
            if let Some(text) = unsafe { first_text(objects) } {
                finish(id, ScanEvent::Scanned(text));
            }
        });
    });
}

unsafe extern "C-unwind" fn close_pressed(
    this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) {
    guard(|| {
        if let Some((id, _)) = scan_of(this) {
            finish(id, ScanEvent::Closed);
        }
    });
}

/// Keeps the camera picture the size of the view and the right way up.
unsafe extern "C-unwind" fn did_layout(this: *mut AnyObject, _cmd: Sel) {
    // SAFETY: UIKit calls this on the main thread with our live controller.
    unsafe {
        let _: () = msg_send_super![this, class!(UIViewController), viewDidLayoutSubviews];
    }
    guard(|| {
        let Some((_, preview)) = scan_of(this) else {
            return;
        };
        // SAFETY: main thread; the view, window, scene and connection are live or null.
        autoreleasepool(|| unsafe {
            let view: *mut AnyObject = msg_send![this, view];
            let bounds: CGRect = msg_send![view, bounds];
            let _: () = msg_send![&*preview, setFrame: bounds];
            let connection: *mut AnyObject = msg_send![&*preview, connection];
            let window: *mut AnyObject = msg_send![view, window];
            if connection.is_null() || window.is_null() {
                return;
            }
            let scene: *mut AnyObject = msg_send![window, windowScene];
            if scene.is_null() {
                return;
            }
            // `UIInterfaceOrientation` and `AVCaptureVideoOrientation` number alike.
            let orientation: isize = msg_send![scene, interfaceOrientation];
            let turns: BOOL = msg_send![connection, isVideoOrientationSupported];
            if from_objc_bool(turns) && (1..=4).contains(&orientation) {
                let _: () = msg_send![connection, setVideoOrientation: orientation];
            }
        });
    });
}

/// The view went away without the Close button, for example dismissed by the system.
unsafe extern "C-unwind" fn did_disappear(this: *mut AnyObject, _cmd: Sel, animated: BOOL) {
    // SAFETY: UIKit calls this on the main thread with our live controller.
    let leaving: BOOL = unsafe {
        let _: () = msg_send_super![this, class!(UIViewController), viewDidDisappear: animated];
        msg_send![this, isBeingDismissed]
    };
    guard(|| {
        if from_objc_bool(leaving)
            && let Some((id, _)) = scan_of(this)
        {
            finish(id, ScanEvent::Closed);
        }
    });
}

fn controller_class() -> Option<&'static Class> {
    const NAME: &CStr = c"MahcodeQrScannerController";
    if let Some(class) = lookup_class(NAME) {
        return Some(class);
    }
    let mut builder = ClassBuilder::new(class!(UIViewController), NAME)?;
    type DidOutput = unsafe extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        *mut AnyObject,
    );
    type Pressed = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
    type Layout = unsafe extern "C-unwind" fn(*mut AnyObject, Sel);
    type Disappear = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, BOOL);
    // SAFETY: each function has the ABI and parameters of the method it implements.
    unsafe {
        builder.add_method(
            sel!(captureOutput:didOutputMetadataObjects:fromConnection:),
            std::mem::transmute::<DidOutput, Imp>(did_output),
            c"v@:@@@",
        );
        builder.add_method(
            sel!(closePressed:),
            std::mem::transmute::<Pressed, Imp>(close_pressed),
            c"v@:@",
        );
        builder.add_method(
            sel!(viewDidLayoutSubviews),
            std::mem::transmute::<Layout, Imp>(did_layout),
            c"v@:",
        );
        builder.add_method(
            sel!(viewDidDisappear:),
            std::mem::transmute::<Disappear, Imp>(did_disappear),
            c"v@:B",
        );
    }
    Some(builder.register())
}
