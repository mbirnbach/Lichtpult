//! Asking the Mac who is there: Touch ID, or a watch that may unlock it.

use std::sync::mpsc::Receiver;

/// A question on its way. Dropping it takes it back.
pub struct Ask {
    pub answer: Receiver<bool>,
    _open: Box<dyn std::any::Any>,
}

impl Ask {
    pub fn new(answer: Receiver<bool>, open: impl std::any::Any) -> Ask {
        Ask { answer, _open: Box::new(open) }
    }
}

/// Asks, and calls the function once the answer is there.
pub type Asker = fn(Box<dyn Fn() + Send>) -> Option<Ask>;

/// None if this computer cannot do it, or nobody set it up.
#[cfg(not(target_os = "macos"))]
pub fn asker() -> Option<Asker> {
    None
}

#[cfg(target_os = "macos")]
pub use mac::asker;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use block2::RcBlock;
    use objc2::{class, ffi::NSInteger, msg_send, rc::Retained, runtime::{AnyObject, Bool}};
    use objc2_foundation::NSString;

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// LAPolicyDeviceOwnerAuthenticationWithBiometricsOrWatch
    const FINGER_OR_WATCH: NSInteger = 4;

    struct Context(Retained<AnyObject>);

    impl Drop for Context {
        fn drop(&mut self) {
            // Takes the system's window away if it still waits.
            let _: () = unsafe { msg_send![&*self.0, invalidate] };
        }
    }

    impl Context {
        fn new() -> Context {
            Context(unsafe { msg_send![class!(LAContext), new] })
        }

        fn able(&self) -> bool {
            let none: *mut *mut AnyObject = std::ptr::null_mut();
            unsafe { msg_send![&*self.0, canEvaluatePolicy: FINGER_OR_WATCH, error: none] }
        }
    }

    pub fn asker() -> Option<Asker> {
        Context::new().able().then_some(ask as Asker)
    }

    fn ask(done: Box<dyn Fn() + Send>) -> Option<Ask> {
        let c = Context::new();
        if !c.able() {
            return None;
        }
        let (send, answer) = std::sync::mpsc::channel();
        // Called once, from a thread of the system.
        let reply = RcBlock::new(move |yes: Bool, _: *mut AnyObject| {
            let _ = send.send(yes.as_bool());
            done();
        });
        // The system puts the name of the app in front.
        let why = NSString::from_str(crate::lang::t("unlock the show"));
        let _: () = unsafe { msg_send![&*c.0, evaluatePolicy: FINGER_OR_WATCH, localizedReason: &*why, reply: &*reply] };
        Some(Ask::new(answer, c))
    }
}

#[cfg(test)]
#[test]
fn can_be_asked_about() {
    // Whatever the answer on this computer: it asks nobody.
    asker();
}
