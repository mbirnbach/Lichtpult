//! Pictures of a kind we cannot read ourselves. The Mac can, and that is where
//! Lightkey projects come from.

#[cfg(not(target_os = "macos"))]
pub fn to_png(_: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(target_os = "macos")]
pub fn to_png(data: &[u8]) -> Option<Vec<u8>> {
    use objc2::{class, msg_send, rc::{autoreleasepool, Retained}, runtime::AnyObject};
    use objc2_foundation::{NSData, NSDictionary};

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    /// NSBitmapImageFileTypePNG
    const PNG: usize = 4;
    autoreleasepool(|_| {
        let data = NSData::with_bytes(data);
        let options = NSDictionary::<AnyObject, AnyObject>::new();
        let picture: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSBitmapImageRep), imageRepWithData: &*data] };
        let png: Option<Retained<NSData>> = unsafe { msg_send![&*picture?, representationUsingType: PNG, properties: &*options] };
        png.map(|p| p.to_vec())
    })
}
