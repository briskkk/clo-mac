//! The macOS status item lives independently of the workbench window.
#[cfg(target_os = "macos")]
mod mac {
    use std::cell::OnceCell;
    use std::ffi::CStr;
    use std::io;

    use cocoa::base::{id, nil, NO, YES};
    use cocoa::foundation::{NSPoint, NSRect, NSSize, NSString};
    use glance_core::{menu_entries, tone_rgba, tooltip, tray_title, BarState, Tone};
    use objc::declare::ClassDecl;
    use objc::runtime::{Object, Sel, BOOL};
    use objc::{class, msg_send, sel, sel_impl};
    use tauri::{AppHandle, Manager};

    use crate::{handle_menu, macos, panel, AppState};

    const LEFT_DOWN: usize = 1;
    const LEFT_UP: usize = 2;
    const RIGHT_UP: usize = 4;
    const IMAGE_LEFT: usize = 2;
    const AUTOSAVE_NAME: &str = "CLOWealthPnL";
    const POSITION_KEY: &str = "NSStatusItem Preferred Position CLOWealthPnL";
    const ICON: &[u8] = include_bytes!("../icons/tray-template.png");

    struct StatusItem {
        item: id,
        controller: id,
        neutral_icon: id,
        app: AppHandle,
    }

    impl Drop for StatusItem {
        fn drop(&mut self) {
            unsafe {
                let bar: id = msg_send![class!(NSStatusBar), systemStatusBar];
                let _: () = msg_send![bar, removeStatusItem: self.item];
                let _: () = msg_send![self.item, release];
                let _: () = msg_send![self.controller, release];
                let _: () = msg_send![self.neutral_icon, release];
            }
        }
    }

    thread_local! {
        static STATUS: OnceCell<StatusItem> = const { OnceCell::new() };
    }

    pub fn create(app: &AppHandle) -> io::Result<()> {
        unsafe {
            seed_preferred_position();
            let bar: id = msg_send![class!(NSStatusBar), systemStatusBar];
            let item: id = msg_send![bar, statusItemWithLength: -1.0f64];
            let button: id = msg_send![item, button];
            if item.is_null() || button.is_null() {
                return Err(io::Error::other("macOS 未创建菜单栏状态项"));
            }
            let _: id = msg_send![item, retain];
            let name = NSString::alloc(nil).init_str(AUTOSAVE_NAME);
            let _: () = msg_send![item, setAutosaveName: name];
            let _: () = msg_send![name, release];
            let _: () = msg_send![item, setVisible: YES];

            let controller = create_controller();
            let _: () = msg_send![button, setTarget: controller];
            let _: () = msg_send![button, setAction: sel!(statusClicked:)];
            let mask = (1 << LEFT_DOWN) | (1 << LEFT_UP) | (1 << RIGHT_UP);
            let _: isize = msg_send![button, sendActionOn: mask];
            let data: id =
                msg_send![class!(NSData), dataWithBytes: ICON.as_ptr() length: ICON.len()];
            let image: id = msg_send![class!(NSImage), alloc];
            let image: id = msg_send![image, initWithData: data];
            if !image.is_null() {
                let _: () = msg_send![image, setTemplate: YES];
                let _: () = msg_send![image, setSize: NSSize::new(15.0, 15.0)];
                let _: () = msg_send![button, setImage: image];
            }
            let _: () = msg_send![button, setImagePosition: IMAGE_LEFT];
            let _ = STATUS.with(|status| {
                status.set(StatusItem {
                    item,
                    controller,
                    neutral_icon: image,
                    app: app.clone(),
                })
            });
            observe_appearance(button);
        }
        Ok(())
    }

    unsafe fn observe_appearance(button: id) {
        let mut class = ClassDecl::new("CloStatusAppearanceObserver", class!(NSView))
            .expect("register CLO status appearance observer");
        class.add_method(
            sel!(viewDidChangeEffectiveAppearance),
            on_appearance_changed as extern "C" fn(&mut Object, Sel),
        );
        let cls = class.register();
        let observer: id = msg_send![cls, alloc];
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let observer: id = msg_send![observer, initWithFrame: frame];
        let _: () = msg_send![button, addSubview: observer];
        let _: () = msg_send![observer, release];
    }

    extern "C" fn on_appearance_changed(view: &mut Object, _: Sel) {
        unsafe {
            let _: () = msg_send![
                super(view, class!(NSView)),
                viewDidChangeEffectiveAppearance
            ];
        }
        let app = STATUS.try_with(|status| status.get().map(|item| item.app.clone()));
        if let Ok(Some(app)) = app {
            // AppKit may update the appearance while attaching the status view.
            // Redraw on the next main-thread pass, after that update is complete.
            tauri::async_runtime::spawn(async move { apply(&app) });
        }
    }

    unsafe fn seed_preferred_position() {
        // New items otherwise join the far left of the status area, which can
        // be obscured by the camera housing. Preserve any position saved by macOS.
        let defaults: id = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let key = NSString::alloc(nil).init_str(POSITION_KEY);
        let saved: id = msg_send![defaults, objectForKey: key];
        if saved.is_null() {
            let _: () = msg_send![defaults, setInteger: 0isize forKey: key];
        }
        let _: () = msg_send![key, release];
    }

    pub fn apply(app: &AppHandle) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            crate::report::sync_scope(&handle);
            let bar = current_bar(&handle);
            STATUS.with(|status| {
                if let Some(status) = status.get() {
                    unsafe {
                        let button: id = msg_send![status.item, button];
                        let palette: id = msg_send![button, effectiveAppearance];
                        let appearance = macos::appearance_kind(palette);
                        set_status_content(button, &bar, appearance, status.neutral_icon);
                        let details = NSString::alloc(nil).init_str(&tooltip(&bar));
                        let _: () = msg_send![button, setToolTip: details];
                        let _: () = msg_send![details, release];
                    }
                }
            });
            panel::refresh(&handle);
        });
    }

    unsafe fn set_status_content(
        button: id,
        bar: &BarState,
        appearance: glance_core::Appearance,
        neutral_icon: id,
    ) {
        let title = NSString::alloc(nil).init_str(&tray_title(bar));
        let _: () = msg_send![button, setTitle: title];
        let font: id =
            msg_send![class!(NSFont), monospacedDigitSystemFontOfSize: 16.0f64 weight: 0.4f64];
        let _: () = msg_send![button, setFont: font];

        let tone = match bar {
            BarState::Ready {
                summary,
                stale: false,
                ..
            } => summary.tone.filter(|_| summary.day_pnl != Some(0.0)),
            _ => None,
        };
        if let Some(tone) = tone {
            let color = macos::srgb_color(tone_rgba(tone, appearance));
            let attributes = [NSFontAttributeName, NSForegroundColorAttributeName];
            let values = [font, color];
            let dict: id = msg_send![class!(NSDictionary),
                dictionaryWithObjects: values.as_ptr() forKeys: attributes.as_ptr() count: attributes.len()];
            let attributed: id = msg_send![class!(NSAttributedString), alloc];
            let attributed: id = msg_send![attributed, initWithString: title attributes: dict];
            let _: () = msg_send![button, setAttributedTitle: attributed];
            let _: () = msg_send![attributed, release];
            let image = draw_trend(tone, color);
            let _: () = msg_send![button, setImage: image];
            let _: () = msg_send![image, release];
        } else {
            let _: () = msg_send![button, setImage: neutral_icon];
        }
        let _: () = msg_send![title, release];
    }

    unsafe fn draw_trend(tone: Tone, color: id) -> id {
        let size = NSSize::new(16.0, 16.0);
        let image: id = msg_send![class!(NSImage), alloc];
        let image: id = msg_send![image, initWithSize: size];
        let _: () = msg_send![image, lockFocus];
        let _: () = msg_send![color, setStroke];
        let curve: id = msg_send![class!(NSBezierPath), bezierPath];
        let point = |x, y| NSPoint::new(x, if tone == Tone::Up { y } else { 16.0 - y });
        let _: () = msg_send![curve, setLineWidth: 1.6f64];
        let _: () = msg_send![curve, setLineCapStyle: 1isize];
        let _: () = msg_send![curve, setLineJoinStyle: 1isize];
        let _: () = msg_send![curve, moveToPoint: point(1.0, 3.0)];
        for (x, y) in [(5.0, 8.0), (8.5, 5.5), (14.5, 12.0)] {
            let _: () = msg_send![curve, lineToPoint: point(x, y)];
        }
        let _: () = msg_send![curve, moveToPoint: point(10.5, 12.0)];
        let _: () = msg_send![curve, lineToPoint: point(14.5, 12.0)];
        let _: () = msg_send![curve, lineToPoint: point(14.5, 8.0)];
        let _: () = msg_send![curve, stroke];
        let _: () = msg_send![image, unlockFocus];
        image
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSFontAttributeName: id;
        static NSForegroundColorAttributeName: id;
    }

    fn current_bar(app: &AppHandle) -> BarState {
        app.state::<AppState>()
            .bar
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    unsafe fn create_controller() -> id {
        let mut class = ClassDecl::new("CloWealthStatusController", class!(NSObject))
            .expect("register CLO status controller");
        class.add_method(
            sel!(statusClicked:),
            on_status_click as extern "C" fn(&mut Object, Sel, id),
        );
        class.add_method(
            sel!(menuSelected:),
            on_menu_selection as extern "C" fn(&mut Object, Sel, id),
        );
        let cls = class.register();
        msg_send![cls, new]
    }

    extern "C" fn on_status_click(_: &mut Object, _: Sel, button: id) {
        STATUS.with(|status| {
            let Some(status) = status.get() else { return };
            unsafe {
                let app: id = msg_send![class!(NSApplication), sharedApplication];
                let event: id = msg_send![app, currentEvent];
                let kind: usize = msg_send![event, type];
                match kind {
                    LEFT_DOWN => panel::on_left_mouse_down(),
                    RIGHT_UP => {
                        panel::hide();
                        show_context_menu(status, button);
                    }
                    _ => panel::on_left_mouse_up(&status.app, button),
                }
            }
        });
    }

    unsafe fn show_context_menu(status: &StatusItem, button: id) {
        let state = current_bar(&status.app);
        let server = glance_core::preset_of(&crate::session::current_base(&status.app));
        let menu: id = msg_send![class!(NSMenu), new];
        let _: () = msg_send![menu, setAutoenablesItems: NO];
        for entry in menu_entries(&state, server) {
            if entry.separator {
                let item: id = msg_send![class!(NSMenuItem), separatorItem];
                let _: () = msg_send![menu, addItem: item];
                continue;
            }
            let item: id = msg_send![class!(NSMenuItem), new];
            let title = NSString::alloc(nil).init_str(&entry.label);
            let action_id = NSString::alloc(nil).init_str(&entry.id);
            let _: () = msg_send![item, setTitle: title];
            let _: () = msg_send![item, setRepresentedObject: action_id];
            let _: () = msg_send![item, setTarget: status.controller];
            let _: () = msg_send![item, setAction: sel!(menuSelected:)];
            let _: () = msg_send![item, setEnabled: if entry.enabled { YES } else { NO }];
            let _: () = msg_send![item, setState: isize::from(entry.checked)];
            let _: () = msg_send![menu, addItem: item];
            let _: () = msg_send![action_id, release];
            let _: () = msg_send![title, release];
            let _: () = msg_send![item, release];
        }
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil atLocation: NSPoint::new(0.0, -2.0) inView: button];
        let _: () = msg_send![menu, release];
    }

    extern "C" fn on_menu_selection(_: &mut Object, _: Sel, item: id) {
        unsafe {
            let action_id: id = msg_send![item, representedObject];
            let bytes: *const i8 = msg_send![action_id, UTF8String];
            if bytes.is_null() {
                return;
            }
            if let Ok(action_id) = CStr::from_ptr(bytes).to_str() {
                STATUS.with(|status| {
                    if let Some(status) = status.get() {
                        handle_menu(&status.app, action_id);
                    }
                });
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{apply, create};

#[cfg(not(target_os = "macos"))]
pub fn create(_: &tauri::AppHandle) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn apply(app: &tauri::AppHandle) {
    crate::report::sync_scope(app);
}
