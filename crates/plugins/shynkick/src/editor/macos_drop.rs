//! Each pinned baseview NSView has its own UUID-named class, disposed on dealloc.
//! Override only that embedded view's drag callbacks. Subclassing would interfere
//! with baseview's dynamic superclass lookup during teardown.
#![allow(unexpected_cfgs)] // objc 0.2 macros check their crate's cargo features.
use crate::worker::ReferenceSession;
use nih_plug::prelude::{Editor, GuiContext, ParentWindowHandle};
use objc::{
    class, msg_send,
    runtime::{BOOL, Class, NO, Object, Sel, YES},
    sel, sel_impl,
};
use std::{
    any::Any,
    collections::HashMap,
    ffi::{CStr, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, Weak, atomic::Ordering},
};

type Id = *mut Object;
static SESSIONS: LazyLock<Mutex<HashMap<usize, Weak<ReferenceSession>>>> =
    LazyLock::new(Default::default);
struct Registration(usize);
impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(session) = SESSIONS
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&self.0))
            .and_then(|w| w.upgrade())
        {
            session.drop_hover.store(false, Ordering::Release);
        }
    }
}
fn session(view: Id) -> Option<Arc<ReferenceSession>> {
    SESSIONS.lock().ok()?.get(&(view as usize))?.upgrade()
}

#[link(name = "objc")]
unsafe extern "C" {
    fn class_replaceMethod(
        cls: *const Class,
        sel: Sel,
        imp: *const c_void,
        types: *const c_char,
    ) -> *const c_void;
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSFilenamesPboardType: Id;
}

// SAFETY: sender is an NSDraggingInfo for the duration of this callback.
// Copy the filesystem bytes before the autorelease pool drains.
unsafe fn wav(sender: Id) -> Option<PathBuf> {
    unsafe {
        if sender.is_null() {
            return None;
        }
        let board: Id = msg_send![sender, draggingPasteboard];
        if board.is_null() {
            return None;
        }
        let url: Id = msg_send![class!(NSURL),URLFromPasteboard:board];
        let local: BOOL = msg_send![url, isFileURL];
        let path: Id = if local == YES {
            msg_send![url, path]
        } else {
            let names: Id = msg_send![board,propertyListForType:NSFilenamesPboardType];
            let array: BOOL = msg_send![names,isKindOfClass:class!(NSArray)];
            if array != YES {
                return None;
            }
            msg_send![names, firstObject]
        };
        let string: BOOL = msg_send![path,isKindOfClass:class!(NSString)];
        if string != YES {
            return None;
        }
        let bytes: *const c_char = msg_send![path, fileSystemRepresentation];
        if bytes.is_null() {
            return None;
        }
        let path = PathBuf::from(OsStr::from_bytes(CStr::from_ptr(bytes).to_bytes()));
        path.extension()?
            .eq_ignore_ascii_case("wav")
            .then_some(path)
    }
}
extern "C" fn hover(view: Id, _: Sel, sender: Id) -> usize {
    let Some(s) = session(view) else {
        return 0;
    };
    let valid = unsafe { wav(sender) }.is_some();
    s.drop_hover.store(valid, Ordering::Release);
    usize::from(valid) // NSDragOperationCopy
}
extern "C" fn leave(view: Id, _: Sel, _: Id) {
    if let Some(s) = session(view) {
        s.drop_hover.store(false, Ordering::Release);
    }
}
extern "C" fn perform(view: Id, _: Sel, sender: Id) -> BOOL {
    let Some(s) = session(view) else {
        return NO;
    };
    s.drop_hover.store(false, Ordering::Release);
    if let Some(path) = unsafe { wav(sender) } {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.request(Some(path)))).is_ok()
        {
            return YES;
        }
    }
    NO
}
unsafe fn children(parent: Id) -> Vec<Id> {
    unsafe {
        let views: Id = msg_send![parent, subviews];
        let count: usize = msg_send![views, count];
        (0..count)
            .map(|i| msg_send![views,objectAtIndex:i])
            .collect()
    }
}
unsafe fn install(view: Id, s: &Arc<ReferenceSession>) -> Option<Registration> {
    // SAFETY: called only for a newly attached baseview child on the AppKit thread.
    // These selectors each take one object argument. NSUInteger is 64-bit on macOS.
    unsafe {
        let cls = (&*view).class();
        if !cls.name().starts_with("BaseviewNSView_") {
            return None;
        }
        SESSIONS
            .lock()
            .ok()?
            .insert(view as usize, Arc::downgrade(s));
        for selector in [sel!(draggingEntered:), sel!(draggingUpdated:)] {
            class_replaceMethod(cls, selector, hover as *const c_void, c"Q@:@".as_ptr());
        }
        for selector in [sel!(draggingExited:), sel!(draggingEnded:)] {
            class_replaceMethod(cls, selector, leave as *const c_void, c"v@:@".as_ptr());
        }
        #[cfg(target_arch = "aarch64")]
        let encoding = c"B@:@";
        #[cfg(not(target_arch = "aarch64"))]
        let encoding = c"c@:@";
        class_replaceMethod(
            cls,
            sel!(performDragOperation:),
            perform as *const c_void,
            encoding.as_ptr(),
        );
        let file: Id = msg_send![class!(NSString),stringWithUTF8String:c"public.file-url".as_ptr()];
        let types: Id = msg_send![class!(NSMutableArray), array];
        let _: () = msg_send![types,addObject:NSFilenamesPboardType];
        let _: () = msg_send![types,addObject:file];
        let _: () = msg_send![view,registerForDraggedTypes:types];
        Some(Registration(view as usize))
    }
}
pub(super) struct DropEditor(pub Box<dyn Editor>, pub Arc<ReferenceSession>);
impl Editor for DropEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let ParentWindowHandle::AppKitNsView(parent_view) = parent else {
            return self.0.spawn(parent, context);
        };
        objc::rc::autoreleasepool(|| {
            let parent_view = parent_view.cast::<Object>();
            // The host supplies a live NSView and baseview attaches its child synchronously.
            let before = unsafe { children(parent_view) };
            let handle = self.0.spawn(parent, context);
            let registration = unsafe { children(parent_view) }
                .into_iter()
                .filter(|v| !before.contains(v))
                .find_map(|v| unsafe { install(v, &self.1) });
            Box::new((registration, handle))
        })
    }
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn set_scale_factor(&self, f: f32) -> bool {
        self.0.set_scale_factor(f)
    }
    fn param_value_changed(&self, id: &str, v: f32) {
        self.0.param_value_changed(id, v)
    }
    fn param_modulation_changed(&self, id: &str, v: f32) {
        self.0.param_modulation_changed(id, v)
    }
    fn param_values_changed(&self) {
        self.0.param_values_changed()
    }
}
