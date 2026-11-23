#[cfg(target_os = "macos")]
pub fn activate() {
    use objc::runtime::{Class, Object};
    use objc::{msg_send, sel, sel_impl};

    unsafe {
        let Some(class) = Class::get("NSApplication") else {
            return;
        };
        let app: *mut Object = msg_send![class, sharedApplication];
        if app.is_null() {
            return;
        }
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn activate() {}

#[cfg(target_os = "macos")]
pub unsafe fn appearance_kind(appearance: cocoa::base::id) -> glance_core::Appearance {
    use cocoa::base::id;
    use glance_core::Appearance;
    use objc::{class, msg_send, sel, sel_impl};

    let names = [NSAppearanceNameAqua, NSAppearanceNameDarkAqua];
    let choices: id =
        msg_send![class!(NSArray), arrayWithObjects: names.as_ptr() count: names.len()];
    let matched: id = msg_send![appearance, bestMatchFromAppearancesWithNames: choices];
    let dark: objc::runtime::BOOL = msg_send![matched, isEqualToString: NSAppearanceNameDarkAqua];
    if dark == objc::runtime::YES {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

#[cfg(target_os = "macos")]
pub unsafe fn palette_appearance(style: glance_core::Appearance) -> cocoa::base::id {
    use objc::{class, msg_send, sel, sel_impl};
    let name = match style {
        glance_core::Appearance::Light => NSAppearanceNameAqua,
        glance_core::Appearance::Dark => NSAppearanceNameDarkAqua,
    };
    msg_send![class!(NSAppearance), appearanceNamed: name]
}

#[cfg(target_os = "macos")]
pub unsafe fn srgb_color([red, green, blue, alpha]: [u8; 4]) -> cocoa::base::id {
    use objc::{class, msg_send, sel, sel_impl};
    msg_send![class!(NSColor),
        colorWithSRGBRed: f64::from(red) / 255.0
        green: f64::from(green) / 255.0
        blue: f64::from(blue) / 255.0
        alpha: f64::from(alpha) / 255.0]
}

#[cfg(target_os = "macos")]
#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSAppearanceNameAqua: cocoa::base::id;
    static NSAppearanceNameDarkAqua: cocoa::base::id;
}
