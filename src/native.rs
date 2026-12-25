//! Bits GPUI doesn't expose: trackpad haptics, macOS "Liquid Glass", and
//! native backdrop layers (static image, animated GIF/WebP via Core Animation,
//! and hardware-accelerated looping video via AVFoundation).
//!
//! Glass works by stacking native views *under* GPUI's (transparent) Metal
//! view: a backdrop (window color, wallpaper, dim) at the bottom, then the
//! layer the water scene draws into, then one `NSGlassEffectView` per glass
//! surface, positioned every frame from the bounds GPUI laid out. GPUI keeps
//! drawing all the content on top. Elsewhere these calls are no-ops and the UI
//! falls back to drawn glass.

use std::{path::Path, sync::Arc};

use gpui::{Bounds, Hsla, Pixels, RenderImage, SharedString, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    /// A plain tap, for buttons.
    Generic,
    /// Snapping into place.
    Alignment,
    /// Crossing a step, like a slider detent.
    LevelChange,
}

/// Synthetic pointer input for debug scripts.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Move,
    Down,
    Drag,
    Up,
    /// Out of the window.
    Leave,
}

/// Media displayed in the native backdrop layer beneath GPUI.
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum BackdropMedia<'a> {
    Image(&'a Path),
    Animated(Arc<RenderImage>),
    Video { path: &'a Path, blur_sigma: f32 },
}

/// What sits under the glass views (or directly under GPUI for native video).
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Backdrop<'a> {
    pub color: Hsla,
    pub media: Option<BackdropMedia<'a>>,
    /// Drawn over the wallpaper; alpha is the amount.
    pub dim: Hsla,
    /// Adds a layer for the water scene, with this corner radius.
    pub scene: Option<Pixels>,
    /// A sheet of glass under the scene, showing what's behind the window.
    pub pane: Option<GlassStyle>,
}

/// A `CAMetalLayer` for another thread to draw into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct SceneLayer(usize);

impl SceneLayer {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn as_ptr(self) -> *mut std::ffi::c_void {
        self.0 as *mut _
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlassStyle {
    pub radius: Pixels,
    pub tint: Option<Hsla>,
    /// The more transparent "clear" variant, for controls over imagery.
    pub clear: bool,
    pub dark: bool,
}

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(not(target_os = "macos"))]
mod fallback {
    use super::*;

    pub fn haptic(_: Haptic) {}

    pub fn glass_supported() -> bool {
        false
    }

    pub fn with_correct_blending<R>(open_window: impl FnOnce() -> R) -> R {
        open_window()
    }

    pub fn underlines_erase() -> bool {
        false
    }

    pub fn glass_begin(_: &Window, _: bool, _: Option<Backdrop>) {}

    pub fn glass_place(_: &Window, _: SharedString, _: Bounds<Pixels>, _: &GlassStyle) {}

    pub fn glass_fade(_: &Window, _: f32) {}

    pub fn glass_end(_: &Window) {}

    pub fn glass_cleanup(_: &Window) {}

    pub fn layer_visible(_: SceneLayer) -> bool {
        true
    }

    pub fn scene_layer(_: &Window) -> Option<SceneLayer> {
        None
    }

    pub fn refresh_rate(_: &Window) -> Option<f32> {
        None
    }

    #[cfg(debug_assertions)]
    pub fn window_number(_: &Window) -> Option<u32> {
        None
    }

    #[cfg(debug_assertions)]
    pub fn capture_window(_: u32, _: bool) -> Option<image::RgbaImage> {
        None
    }

    #[cfg(debug_assertions)]
    pub fn park_window(_: &Window) {}

    #[cfg(debug_assertions)]
    pub fn pretend_seen() {}

    #[cfg(debug_assertions)]
    pub fn draw_unseen(_: usize) {}

    #[cfg(debug_assertions)]
    pub fn pointer_target(_: &Window) -> Option<usize> {
        None
    }

    #[cfg(debug_assertions)]
    pub fn send_pointer(_: usize, _: Pointer, _: gpui::Point<Pixels>) {}

    #[cfg(debug_assertions)]
    pub fn send_scroll(_: usize, _: gpui::Point<Pixels>, _: f32) {}
}

#[cfg(not(target_os = "macos"))]
pub use fallback::*;

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)] // objc 0.2's macros check a cfg this crate doesn't define.
mod mac {
    use super::*;
    use gpui::ImageId;
    use image::{DynamicImage, RgbImage};
    use objc::{
        class, msg_send,
        rc::autoreleasepool,
        runtime::{self, Class, Object, Sel, BOOL, NO, YES},
        sel, sel_impl,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        cell::{Cell, RefCell},
        collections::{HashMap, HashSet},
        ffi::{c_void, CString},
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, Ordering},
            Once, OnceLock,
        },
        time::{Duration, Instant},
    };

    type Id = *mut Object;
    const NIL: Id = std::ptr::null_mut();

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    unsafe impl objc::Encode for CGRect {
        fn encode() -> objc::Encoding {
            unsafe { objc::Encoding::from_str("{CGRect={CGPoint=dd}{CGSize=dd}}") }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct CGSize {
        w: f64,
        h: f64,
    }

    unsafe impl objc::Encode for CGSize {
        fn encode() -> objc::Encoding {
            unsafe { objc::Encoding::from_str("{CGSize=dd}") }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    unsafe impl objc::Encode for CMTime {
        fn encode() -> objc::Encoding {
            unsafe { objc::Encoding::from_str("{?=qiIq}") }
        }
    }

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVLayerVideoGravityResizeAspectFill: Id;
    }

    #[link(name = "QuartzCore", kind = "framework")]
    extern "C" {}

    #[link(name = "CoreImage", kind = "framework")]
    extern "C" {}

    #[link(name = "CoreMedia", kind = "framework")]
    extern "C" {}

    type CFRunLoopTimerCallBack = extern "C" fn(timer: *const c_void, info: *mut c_void);

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRelease(cf: *const c_void);
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
        fn CFAbsoluteTimeGetCurrent() -> f64;
        fn CFRunLoopGetMain() -> *const c_void;
        fn CFRunLoopAddTimer(rl: *const c_void, timer: *const c_void, mode: *const c_void);
        fn CFRunLoopTimerCreate(
            allocator: *const c_void,
            fire_date: f64,
            interval: f64,
            flags: usize,
            order: isize,
            callout: CFRunLoopTimerCallBack,
            context: *const c_void,
        ) -> *const c_void;
        fn CFRunLoopTimerSetNextFireDate(timer: *const c_void, fire_date: f64);
        fn CFRunLoopTimerInvalidate(timer: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGColorSpaceRelease(space: *const c_void);
        fn CGDataProviderCreateWithCFData(data: *const c_void) -> *const c_void;
        fn CGDataProviderRelease(provider: *const c_void);
        fn CGImageCreate(
            width: usize,
            height: usize,
            bits_per_component: usize,
            bits_per_pixel: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
            provider: *const c_void,
            decode: *const f64,
            should_interpolate: bool,
            intent: u32,
        ) -> *const c_void;
        fn CGImageRelease(image: *const c_void);
        fn CGImageGetWidth(image: *const c_void) -> usize;
        fn CGImageGetHeight(image: *const c_void) -> usize;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, rect: CGRect, image: *const c_void);
        fn CGContextRelease(ctx: *const c_void);
    }

    const NS_WINDOW_BELOW: isize = -1;
    const NS_VIEW_WIDTH_SIZABLE: usize = 2;
    const NS_VIEW_HEIGHT_SIZABLE: usize = 16;
    const NS_WINDOW_OCCLUSION_VISIBLE: usize = 1 << 1;
    /// Large non-zero interval so `CFRunLoopTimer` stays repeating instead of auto-invalidating.
    const ANIM_TIMER_REPEAT_INTERVAL: f64 = 365.0 * 86400.0;
    /// `kCGImageByteOrder32Little | kCGImageAlphaPremultipliedFirst` (BGRA premultiplied).
    const BITMAP_BGRA_PREMULTIPLIED: u32 = (2 << 12) | 2;
    /// `kCGImageAlphaNoneSkipLast` (big-endian RGBX).
    const BITMAP_RGBX: u32 = 5;

    pub fn haptic(pattern: Haptic) {
        let pattern: isize = match pattern {
            Haptic::Generic => 0,
            Haptic::Alignment => 1,
            Haptic::LevelChange => 2,
        };
        unsafe {
            let performer: Id = msg_send![class!(NSHapticFeedbackManager), defaultPerformer];
            if !performer.is_null() {
                // NSHapticFeedbackPerformanceTimeNow
                let _: () =
                    msg_send![performer, performFeedbackPattern: pattern performanceTime: 1isize];
            }
        }
    }

    fn glass_class() -> Option<&'static Class> {
        static CLASS: OnceLock<Option<usize>> = OnceLock::new();
        CLASS
            .get_or_init(|| Class::get("NSGlassEffectView").map(|c| c as *const Class as usize))
            .map(|ptr| unsafe { &*(ptr as *const Class) })
    }

    /// `NSGlassEffectView` arrived in macOS 26.
    pub fn glass_supported() -> bool {
        glass_class().is_some()
    }

    /// Set once underlines erase what's under them, see below.
    static ERASES: AtomicBool = AtomicBool::new(false);

    /// Whether `Window::paint_underline` takes away what was painted before it
    /// instead of adding to it.
    pub fn underlines_erase() -> bool {
        ERASES.load(Ordering::Relaxed)
    }

    /// Changes how GPUI 0.2.2 blends what it draws on macOS, on its way to Metal
    /// while a window's pipelines are built. Only on this thread and only during
    /// `open_window`; other users of Metal in the process aren't affected.
    ///
    /// It adds up the alpha of everything instead of blending it. In a see-through
    /// window, translucent layers on top of each other come out too opaque, which
    /// greys them: light glass looks dirty. That's one wrong blend factor.
    ///
    /// Underlines turn into an eraser: glass in front of the interface needs a hole
    /// in it, for the scene below to show the glass. Nothing else can make one, and
    /// there are no other underlines.
    pub fn with_correct_blending<R>(open_window: impl FnOnce() -> R) -> R {
        thread_local! {
            static CORRECTING: Cell<bool> = const { Cell::new(false) };
            static ERASER: Cell<bool> = const { Cell::new(false) };
        }
        type SetFactor = extern "C" fn(&Object, Sel, usize);
        type SetLabel = extern "C" fn(&Object, Sel, Id);
        static FACTOR: OnceLock<SetFactor> = OnceLock::new();
        static LABEL: OnceLock<SetLabel> = OnceLock::new();
        static INSTALLED: Once = Once::new();

        const ZERO: usize = 0;
        const ONE: usize = 1;
        const ONE_MINUS_SOURCE_ALPHA: usize = 5;

        extern "C" fn set_label(this: &Object, selector: Sel, label: Id) {
            if CORRECTING.get() && !label.is_null() {
                let same: BOOL = unsafe { msg_send![label, isEqualToString: nsstring("underlines")] };
                ERASER.set(same == YES);
            }
            if let Some(original) = LABEL.get() {
                original(this, selector, label);
            }
        }

        // The last one GPUI sets.
        extern "C" fn set_factor(this: &Object, selector: Sel, factor: usize) {
            let factor = match factor {
                ONE if CORRECTING.get() => ONE_MINUS_SOURCE_ALPHA,
                factor => factor,
            };
            if let Some(original) = FACTOR.get() {
                original(this, selector, factor);
            }
            if CORRECTING.get() && ERASER.take() {
                unsafe {
                    let _: () = msg_send![this, setSourceRGBBlendFactor: ZERO];
                    let _: () = msg_send![this, setSourceAlphaBlendFactor: ZERO];
                }
                ERASES.store(true, Ordering::Relaxed);
            }
        }

        /// Puts `new` in the place of a method and returns what was there.
        unsafe fn replace(object: Id, selector: Sel, new: runtime::Imp) -> Option<runtime::Imp> {
            if object.is_null() {
                return None;
            }
            // The class behind the public one is private; the instance knows it.
            let method = runtime::class_getInstanceMethod(runtime::object_getClass(object), selector);
            if method.is_null() {
                return None;
            }
            Some(runtime::method_setImplementation(method.cast_mut(), new))
        }

        INSTALLED.call_once(|| unsafe {
            let Some(class) = Class::get("MTLRenderPipelineDescriptor") else {
                return;
            };
            let pipeline: Id = msg_send![class, new];
            let attachments: Id = msg_send![pipeline, colorAttachments];
            let attachment: Id = msg_send![attachments, objectAtIndexedSubscript: 0usize];
            let new = std::mem::transmute::<SetFactor, runtime::Imp>(set_factor);
            if let Some(old) = replace(attachment, sel!(setDestinationAlphaBlendFactor:), new) {
                FACTOR.set(std::mem::transmute::<runtime::Imp, SetFactor>(old)).ok();
            }
            let new = std::mem::transmute::<SetLabel, runtime::Imp>(set_label);
            if let Some(old) = replace(pipeline, sel!(setLabel:), new) {
                LABEL.set(std::mem::transmute::<runtime::Imp, SetLabel>(old)).ok();
            }
            let _: () = msg_send![pipeline, release];
        });
        CORRECTING.set(true);
        let result = open_window();
        CORRECTING.set(false);
        result
    }

    /// Extracts frame 0 from an AVFoundation-supported video (MP4/MOV/M4V)
    /// without invoking external tools. Safe to call from a background thread.
    pub fn extract_video_frame(path: &Path) -> Option<DynamicImage> {
        autoreleasepool(|| unsafe {
            let url: Id =
                msg_send![class!(NSURL), fileURLWithPath: nsstring(&path.to_string_lossy())];
            if url.is_null() {
                return None;
            }
            let asset: Id = msg_send![class!(AVURLAsset), URLAssetWithURL: url options: NIL];
            if asset.is_null() {
                return None;
            }
            let generator: Id =
                msg_send![class!(AVAssetImageGenerator), assetImageGeneratorWithAsset: asset];
            if generator.is_null() {
                return None;
            }
            let _: () = msg_send![generator, setAppliesPreferredTrackTransform: YES];
            let max_size = CGSize {
                w: 1920.0,
                h: 1920.0,
            };
            let _: () = msg_send![generator, setMaximumSize: max_size];

            let zero = CMTime {
                value: 0,
                timescale: 600,
                flags: 1,
                epoch: 0,
            };
            let mut actual = CMTime {
                value: 0,
                timescale: 0,
                flags: 0,
                epoch: 0,
            };
            let mut err: Id = NIL;
            let cg_image: *const c_void = msg_send![
                generator,
                copyCGImageAtTime: zero
                actualTime: &mut actual
                error: &mut err
            ];
            if cg_image.is_null() {
                return None;
            }

            let w = CGImageGetWidth(cg_image);
            let h = CGImageGetHeight(cg_image);
            if w == 0 || h == 0 {
                CGImageRelease(cg_image);
                return None;
            }

            let space = CGColorSpaceCreateDeviceRGB();
            let mut rgbx = vec![0u8; w * h * 4];
            let ctx = CGBitmapContextCreate(
                rgbx.as_mut_ptr() as *mut c_void,
                w,
                h,
                8,
                w * 4,
                space,
                BITMAP_RGBX,
            );
            let result = if !ctx.is_null() {
                CGContextDrawImage(
                    ctx,
                    CGRect {
                        x: 0.0,
                        y: 0.0,
                        w: w as f64,
                        h: h as f64,
                    },
                    cg_image,
                );
                let mut rgb = Vec::with_capacity(w * h * 3);
                for px in rgbx.as_chunks::<4>().0 {
                    rgb.extend_from_slice(&px[..3]);
                }
                RgbImage::from_raw(w as u32, h as u32, rgb).map(DynamicImage::ImageRgb8)
            } else {
                None
            };

            if !ctx.is_null() {
                CGContextRelease(ctx);
            }
            CGColorSpaceRelease(space);
            CGImageRelease(cg_image);
            result
        })
    }

    /// Copies a `CGImage` into RGB, tolerating any source pixel format.
    #[cfg(debug_assertions)]
    unsafe fn rgba_from_cgimage(cg_image: *const c_void) -> Option<image::RgbaImage> {
        let (w, h) = (CGImageGetWidth(cg_image), CGImageGetHeight(cg_image));
        let space = CGColorSpaceCreateDeviceRGB();
        let mut pixels = vec![0u8; w * h * 4];
        // kCGImageAlphaPremultipliedLast
        let ctx = CGBitmapContextCreate(
            pixels.as_mut_ptr() as *mut c_void,
            w,
            h,
            8,
            w * 4,
            space,
            1,
        );
        CGColorSpaceRelease(space);
        if ctx.is_null() {
            return None;
        }
        let rect = CGRect {
            x: 0.,
            y: 0.,
            w: w as f64,
            h: h as f64,
        };
        CGContextDrawImage(ctx, rect, cg_image);
        CGContextRelease(ctx);
        image::RgbaImage::from_raw(w as u32, h as u32, pixels)
    }

    /// What the window server calls this window.
    #[cfg(debug_assertions)]
    pub fn window_number(window: &Window) -> Option<u32> {
        let gpui = gpui_view(window)?;
        let number: isize = unsafe {
            let ns_window: Id = msg_send![gpui, window];
            msg_send![ns_window, windowNumber]
        };
        u32::try_from(number).ok()
    }

    /// Screenshot of one window alone, glass included, on any thread. An app may
    /// read its own windows without the Screen Recording permission.
    #[cfg(debug_assertions)]
    pub fn capture_window(number: u32, retina: bool) -> Option<image::RgbaImage> {
        extern "C" {
            fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
        }
        type CreateImage = unsafe extern "C" fn(CGRect, u32, u32, u32) -> *const c_void;
        const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
        // "Bounds ignore framing" (no shadow), and perhaps "nominal resolution".
        let options = if retina { 1 } else { 1 | 1 << 4 };
        unsafe {
            // Marked unavailable in recent SDKs, so it's looked up by name.
            let symbol = dlsym(RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
            if symbol.is_null() {
                return None;
            }
            let create: CreateImage = std::mem::transmute(symbol);
            // CGRectNull, for the window's own bounds.
            let null = CGRect {
                x: f64::INFINITY,
                y: f64::INFINITY,
                w: 0.,
                h: 0.,
            };
            const INCLUDING_WINDOW: u32 = 1 << 3;
            let cg = create(null, INCLUDING_WINDOW, number, options);
            if cg.is_null() {
                return None;
            }
            let image = rgba_from_cgimage(cg);
            CGImageRelease(cg);
            image
        }
    }

    /// Slides the window almost off the right edge, so scripts can run without
    /// covering what the user is doing.
    #[cfg(debug_assertions)]
    pub fn park_window(window: &Window) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        unsafe {
            let ns_window: Id = msg_send![gpui, window];
            let screen: Id = msg_send![class!(NSScreen), mainScreen];
            let frame: CGRect = msg_send![ns_window, frame];
            let area: CGRect = msg_send![screen, frame];
            let to = CGRect {
                x: area.x + area.w - 2.,
                ..frame
            };
            // Nothing may cover the sliver left on screen, in any space, or macOS
            // stops drawing the window: floating, all spaces, over full screen
            // (which only accessory apps may do).
            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            let _: BOOL = msg_send![app, setActivationPolicy: 1isize];
            let _: () = msg_send![ns_window, setLevel: 3isize];
            let _: () = msg_send![ns_window, setCollectionBehavior: 1usize | (1 << 8)];
            let _: () = msg_send![ns_window, setFrame: to display: YES];
            let _: () = msg_send![ns_window, orderFrontRegardless];
        }
    }

    /// Whether any part of the view's window is on screen.
    unsafe fn on_screen(gpui: Id) -> bool {
        let ns_window: Id = msg_send![gpui, window];
        let state: usize = msg_send![ns_window, occlusionState];
        state & NS_WINDOW_OCCLUSION_VISIBLE != 0
    }

    /// Makes the app believe its windows are on screen, so that scripts also work
    /// while they're covered or the screen is locked.
    #[cfg(debug_assertions)]
    pub fn pretend_seen() {
        type Getter = extern "C" fn(&Object, Sel) -> usize;
        extern "C" fn seen(_: &Object, _: Sel) -> usize {
            NS_WINDOW_OCCLUSION_VISIBLE
        }
        if let Some(class) = Class::get("GPUIWindow") {
            let types = CString::new("Q@:").unwrap_or_default();
            unsafe {
                let method = std::mem::transmute::<Getter, runtime::Imp>(seen);
                let class = class as *const Class as *mut Class;
                runtime::class_addMethod(class, sel!(occlusionState), method, types.as_ptr());
            }
        }
    }

    /// Draws a frame, which macOS doesn't ask for when nobody can see the window.
    /// `target` is from [`pointer_target`] and nothing may be borrowing the window.
    #[cfg(debug_assertions)]
    pub fn draw_unseen(target: usize) {
        let view = target as Id;
        unsafe {
            let window: Id = msg_send![view, window];
            if window.is_null() {
                return;
            }
            let state: usize = msg_send![super(window, class!(NSWindow)), occlusionState];
            if state & NS_WINDOW_OCCLUSION_VISIBLE == 0 {
                let layer: Id = msg_send![view, layer];
                let _: () = msg_send![view, displayLayer: layer];
            }
        }
    }

    #[cfg(debug_assertions)]
    pub fn pointer_target(window: &Window) -> Option<usize> {
        gpui_view(window).map(|view| view as usize)
    }

    #[cfg(debug_assertions)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[cfg(debug_assertions)]
    unsafe impl objc::Encode for CGPoint {
        fn encode() -> objc::Encoding {
            unsafe { objc::Encoding::from_str("{CGPoint=dd}") }
        }
    }

    /// Calls the view's own mouse handlers with a made-up `NSEvent`.
    #[cfg(debug_assertions)]
    pub fn send_pointer(target: usize, kind: Pointer, at: gpui::Point<Pixels>) {
        let view = target as Id;
        let event_type: usize = match kind {
            Pointer::Down => 1,
            Pointer::Up => 2,
            Pointer::Move => 5,
            Pointer::Drag => 6,
            Pointer::Leave => 9,
        };
        unsafe {
            let window: Id = msg_send![view, window];
            let number: isize = msg_send![window, windowNumber];
            let location = CGPoint {
                x: f32::from(at.x) as f64,
                y: bounds_of(view).h - f32::from(at.y) as f64,
            };
            let info: Id = msg_send![class!(NSProcessInfo), processInfo];
            let uptime: f64 = msg_send![info, systemUptime];
            let event: Id = if kind == Pointer::Leave {
                msg_send![class!(NSEvent), enterExitEventWithType: event_type
                    location: location modifierFlags: 0usize timestamp: uptime
                    windowNumber: number context: NIL eventNumber: 0isize
                    trackingNumber: 0isize userData: NIL]
            } else {
                msg_send![class!(NSEvent), mouseEventWithType: event_type
                    location: location modifierFlags: 0usize timestamp: uptime
                    windowNumber: number context: NIL eventNumber: 0isize clickCount: 1isize
                    pressure: 1.0f32]
            };
            let _: () = match kind {
                Pointer::Down => msg_send![view, mouseDown: event],
                Pointer::Up => msg_send![view, mouseUp: event],
                Pointer::Move => msg_send![view, mouseMoved: event],
                Pointer::Drag => msg_send![view, mouseDragged: event],
                Pointer::Leave => msg_send![view, mouseExited: event],
            };
        }
    }

    /// The same for the wheel, `by` pixels further down.
    #[cfg(debug_assertions)]
    pub fn send_scroll(target: usize, at: gpui::Point<Pixels>, by: f32) {
        extern "C" {
            fn CGEventCreateScrollWheelEvent2(
                source: *const c_void,
                units: u32,
                wheels: u32,
                down: i32,
                right: i32,
                third: i32,
            ) -> *const c_void;
            fn CGEventSetLocation(event: *const c_void, location: CGPoint);
            fn CGMainDisplayID() -> u32;
            fn CGDisplayBounds(display: u32) -> CGRect;
        }
        const PIXELS: u32 = 0;
        let view = target as Id;
        unsafe {
            let event = CGEventCreateScrollWheelEvent2(std::ptr::null(), PIXELS, 1, -by as i32, 0, 0);
            // It belongs to no window: what GPUI takes for a place in its own is one on
            // the screen, from the bottom.
            let up = bounds_of(view).h - f32::from(at.y) as f64;
            let location = CGPoint {
                x: f32::from(at.x) as f64,
                y: CGDisplayBounds(CGMainDisplayID()).h - up,
            };
            CGEventSetLocation(event, location);
            let wheel: Id = msg_send![class!(NSEvent), eventWithCGEvent: event];
            let _: () = msg_send![view, scrollWheel: wheel];
            CFRelease(event);
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum MediaKey {
        Image(PathBuf),
        Animated(ImageId),
        Video(PathBuf),
    }

    struct AnimatedBackdrop {
        view: Id,
        layer: Id,
        frames: Vec<*const c_void>,
        delays: Vec<Duration>,
        current: usize,
        next_frame_at: Instant,
    }

    struct VideoBackdrop {
        clip_view: Id,
        video_view: Id,
        player_layer: Id,
        player: Id,
        looper: Id,
        blur_sigma: f32,
    }

    struct SceneView {
        view: Id,
        layer: Id,
        scale: f32,
    }

    struct Surface {
        view: Id,
        frame: CGRect,
        style: GlassStyle,
        alpha: f32,
        hidden: bool,
    }

    struct Host {
        parent: Id,
        color_view: Option<Id>,
        image_view: Option<Id>,
        animated: Option<AnimatedBackdrop>,
        video: Option<VideoBackdrop>,
        dim_view: Option<Id>,
        pane: Option<(Id, GlassStyle)>,
        scene: Option<SceneView>,
        color: Option<Hsla>,
        dim: Option<Hsla>,
        media_key: Option<MediaKey>,
        surfaces: HashMap<SharedString, Surface>,
        seen: HashSet<SharedString>,
        /// Opacity of the surfaces placed from here on.
        fade: f32,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                parent: NIL,
                color_view: None,
                image_view: None,
                animated: None,
                video: None,
                dim_view: None,
                pane: None,
                scene: None,
                color: None,
                dim: None,
                media_key: None,
                surfaces: HashMap::new(),
                seen: HashSet::new(),
                fade: 1.,
            }
        }
    }

    thread_local! {
        /// Keyed by GPUI's NSView, one per window.
        static HOSTS: RefCell<HashMap<usize, Host>> = RefCell::new(HashMap::new());
        /// Shared main-runloop timer advancing animated GIF/WebP backdrops.
        static ANIM_TIMER: Cell<*const c_void> = const { Cell::new(std::ptr::null()) };
    }

    fn gpui_view(window: &Window) -> Option<Id> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as Id),
            _ => None,
        }
    }

    unsafe fn nscolor(c: Hsla) -> Id {
        let rgb = c.to_rgb();
        msg_send![class!(NSColor), colorWithSRGBRed: rgb.r as f64 green: rgb.g as f64 blue: rgb.b as f64 alpha: c.a as f64]
    }

    unsafe fn nsstring(s: &str) -> Id {
        let c = CString::new(s).unwrap_or_default();
        msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
    }

    unsafe fn bounds_of(view: Id) -> CGRect {
        msg_send![view, bounds]
    }

    /// A plain layer-backed view filling `parent`, inserted right below GPUI's view.
    unsafe fn fill_view(gpui: Id) -> Id {
        let parent: Id = msg_send![gpui, superview];
        let view: Id = msg_send![class!(NSView), alloc];
        let view: Id = msg_send![view, initWithFrame: bounds_of(parent)];
        let _: () = msg_send![view, setWantsLayer: YES];
        let _: () =
            msg_send![view, setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE];
        let _: () =
            msg_send![parent, addSubview: view positioned: NS_WINDOW_BELOW relativeTo: gpui];
        view
    }

    unsafe fn set_layer_color(view: Id, color: Hsla) {
        let layer: Id = msg_send![view, layer];
        let cg: *const c_void = msg_send![nscolor(color), CGColor];
        let _: () = msg_send![layer, setBackgroundColor: cg];
    }

    unsafe fn remove(view: Id) {
        let _: () = msg_send![view, removeFromSuperview];
        let _: () = msg_send![view, release];
    }

    unsafe fn teardown_media(host: &mut Host) {
        if let Some(view) = host.image_view.take() {
            remove(view);
        }
        if let Some(anim) = host.animated.take() {
            let _: () = msg_send![anim.layer, setContents: NIL];
            let _: () = msg_send![anim.layer, release];
            for cg in anim.frames {
                CGImageRelease(cg);
            }
            remove(anim.view);
        }
        if let Some(video) = host.video.take() {
            let _: () = msg_send![video.player, pause];
            let _: () = msg_send![video.looper, disableLooping];
            let _: () = msg_send![video.player_layer, setPlayer: NIL];
            let _: () = msg_send![video.looper, release];
            let _: () = msg_send![video.player, release];
            remove(video.video_view);
            remove(video.clip_view);
        }
        if let Some(view) = host.dim_view.take() {
            remove(view);
        }
        host.dim = None;
        host.media_key = None;
    }

    unsafe fn ensure_anim_timer(delay: Duration) {
        let fire_date = CFAbsoluteTimeGetCurrent() + delay.as_secs_f64().max(0.01);
        let existing = ANIM_TIMER.with(Cell::get);
        if existing.is_null() {
            let timer = CFRunLoopTimerCreate(
                std::ptr::null(),
                fire_date,
                ANIM_TIMER_REPEAT_INTERVAL,
                0,
                0,
                anim_timer_callback,
                std::ptr::null(),
            );
            if !timer.is_null() {
                CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
                ANIM_TIMER.with(|cell| cell.set(timer));
            }
        } else {
            CFRunLoopTimerSetNextFireDate(existing, fire_date);
        }
    }

    unsafe fn stop_anim_timer() {
        let timer = ANIM_TIMER.with(|cell| cell.replace(std::ptr::null()));
        if !timer.is_null() {
            CFRunLoopTimerInvalidate(timer);
            CFRelease(timer);
        }
    }

    fn sync_anim_timer(hosts: &HashMap<usize, Host>, reschedule_existing: bool) {
        let now = Instant::now();
        let min_wait = hosts
            .values()
            .filter_map(|h| h.animated.as_ref())
            .filter(|a| a.frames.len() > 1)
            .map(|a| a.next_frame_at.saturating_duration_since(now))
            .min();
        unsafe {
            match min_wait {
                Some(wait) => {
                    if reschedule_existing || ANIM_TIMER.with(Cell::get).is_null() {
                        ensure_anim_timer(wait);
                    }
                }
                None => stop_anim_timer(),
            }
        }
    }

    unsafe fn tick_animated_backdrop(anim: &mut AnimatedBackdrop, now: Instant) -> Duration {
        let window: Id = msg_send![anim.view, window];
        let visible = if window.is_null() {
            false
        } else {
            let is_vis: BOOL = msg_send![window, isVisible];
            let is_mini: BOOL = msg_send![window, isMiniaturized];
            let occ: usize = msg_send![window, occlusionState];
            is_vis == YES && is_mini == NO && (occ & NS_WINDOW_OCCLUSION_VISIBLE) != 0
        };
        if !visible {
            // Pause GPU uploads while hidden, minimized or occluded, and resume immediately when visible.
            anim.next_frame_at = now;
            return Duration::from_millis(250);
        }
        if now >= anim.next_frame_at {
            anim.current = (anim.current + 1) % anim.frames.len();
            let delay = anim.delays[anim.current];
            anim.next_frame_at = now + delay;
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions: YES];
            let _: () = msg_send![anim.layer, setContents: anim.frames[anim.current]];
            let _: () = msg_send![class!(CATransaction), commit];
            delay
        } else {
            anim.next_frame_at.saturating_duration_since(now)
        }
    }

    extern "C" fn anim_timer_callback(_timer: *const c_void, _info: *mut c_void) {
        autoreleasepool(|| {
            let next_wait = HOSTS.with(|cell| match cell.try_borrow_mut() {
                Ok(mut hosts) => {
                    let now = Instant::now();
                    let mut min_wait: Option<Duration> = None;
                    for host in hosts.values_mut() {
                        let Some(anim) = host.animated.as_mut() else {
                            continue;
                        };
                        if anim.frames.len() <= 1 {
                            continue;
                        }
                        let wait = unsafe { tick_animated_backdrop(anim, now) };
                        min_wait = Some(match min_wait {
                            Some(prev) => prev.min(wait),
                            None => wait,
                        });
                    }
                    min_wait
                }
                // Currently inside a synchronous GPUI frame; retry on the next tick.
                Err(_) => Some(Duration::from_millis(16)),
            });
            unsafe {
                match next_wait {
                    Some(wait) => ensure_anim_timer(wait),
                    None => stop_anim_timer(),
                }
            }
        });
    }

    /// Starts a frame. `glass_enabled` controls Liquid Glass surfaces; `backdrop`
    /// controls the native backdrop layer (used for Liquid Glass and for native
    /// video playback even when Liquid Glass is off).
    pub fn glass_begin(window: &Window, glass_enabled: bool, backdrop: Option<Backdrop>) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        let glass_active = glass_enabled && glass_supported();
        let need_host = glass_active || backdrop.is_some();

        HOSTS.with_borrow_mut(|hosts| {
            let key = gpui as usize;
            let parent: Id = unsafe { msg_send![gpui, superview] };
            // A host left behind by a closed window whose view address got reused.
            let stale = hosts.get(&key).is_some_and(|h| h.parent != parent);
            if !need_host || stale {
                if let Some(host) = hosts.remove(&key) {
                    unsafe { teardown(host) };
                }
                if !need_host {
                    sync_anim_timer(hosts, true);
                    return;
                }
            }
            let host = hosts.entry(key).or_insert_with(|| Host {
                parent,
                ..Host::default()
            });
            host.seen.clear();
            host.fade = 1.;
            if !glass_active && !host.surfaces.is_empty() {
                for surface in host.surfaces.drain().map(|(_, s)| s) {
                    unsafe { remove(surface.view) };
                }
            }
            let media_changed = if let Some(backdrop) = backdrop {
                unsafe { sync_backdrop(host, gpui, &backdrop, window.scale_factor()) }
            } else {
                let had_anim = host.animated.is_some();
                unsafe {
                    teardown_media(host);
                    teardown_scene(host);
                    if let Some((view, _)) = host.pane.take() {
                        remove(view);
                    }
                    if let Some(view) = host.color_view.take() {
                        remove(view);
                    }
                    host.color = None;
                }
                had_anim
            };
            sync_anim_timer(hosts, media_changed);
        });
    }

    unsafe fn teardown_scene(host: &mut Host) {
        if let Some(scene) = host.scene.take() {
            // Whoever draws into the layer holds on to it for as long as needed.
            remove(scene.view);
            let _: () = msg_send![scene.layer, release];
        }
    }

    unsafe fn install_scene(gpui: Id, corner: Pixels) -> SceneView {
        let parent: Id = msg_send![gpui, superview];
        let frame = bounds_of(parent);
        let layer: Id = msg_send![class!(CAMetalLayer), layer];
        let _: Id = msg_send![layer, retain];
        let _: () = msg_send![layer, setFrame: frame];
        // While resizing, the last frame stays put instead of stretching.
        let _: () = msg_send![layer, setContentsGravity: nsstring("topLeft")];
        // Follow the view at once; layers animate these by default.
        let null: Id = msg_send![class!(NSNull), null];
        let actions: Id = msg_send![class!(NSMutableDictionary), dictionary];
        for key in ["bounds", "position", "contents", "contentsScale"] {
            let _: () = msg_send![actions, setObject: null forKey: nsstring(key)];
        }
        let _: () = msg_send![layer, setActions: actions];
        let view: Id = msg_send![class!(NSView), alloc];
        let view: Id = msg_send![view, initWithFrame: frame];
        let _: () =
            msg_send![view, setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE];
        // `setLayer:` first makes AppKit host this layer instead of its own.
        let _: () = msg_send![view, setLayer: layer];
        let _: () = msg_send![view, setWantsLayer: YES];
        let corner = f32::from(corner) as f64;
        if corner > 0. {
            // On the view as well: AppKit turns the layer's clipping off again
            // for views that don't ask for it.
            let _: () = msg_send![view, setClipsToBounds: YES];
            let _: () = msg_send![layer, setCornerRadius: corner];
            let _: () = msg_send![layer, setMasksToBounds: YES];
        }
        SceneView {
            view,
            layer,
            scale: 0.,
        }
    }

    /// The layer asked for by [`Backdrop::scene`], once the frame has begun.
    pub fn scene_layer(window: &Window) -> Option<SceneLayer> {
        let gpui = gpui_view(window)?;
        HOSTS.with_borrow(|hosts| {
            let scene = hosts.get(&(gpui as usize))?.scene.as_ref()?;
            Some(SceneLayer(scene.layer as usize))
        })
    }

    /// How many frames a second the display with this window can show, since macOS 12.
    pub fn refresh_rate(window: &Window) -> Option<f32> {
        let gpui = gpui_view(window)?;
        unsafe {
            let window: Id = msg_send![gpui, window];
            if window.is_null() {
                return None;
            }
            let screen: Id = msg_send![window, screen];
            if screen.is_null() {
                return None;
            }
            let rate = sel!(maximumFramesPerSecond);
            let knows: BOOL = msg_send![screen, respondsToSelector: rate];
            if knows == NO {
                return None;
            }
            let fps: isize = msg_send![screen, maximumFramesPerSecond];
            (fps > 0).then_some(fps as f32)
        }
    }

    /// Whether the window showing this layer is on screen.
    pub fn layer_visible(layer: SceneLayer) -> bool {
        let shows = |host: &Host| {
            let scene = host.scene.as_ref();
            scene.is_some_and(|scene| scene.layer as usize == layer.0)
        };
        HOSTS.with_borrow(|hosts| {
            let mut hosts = hosts.iter();
            hosts.any(|(gpui, host)| shows(host) && unsafe { on_screen(*gpui as Id) })
        })
    }

    unsafe fn teardown(mut host: Host) {
        teardown_media(&mut host);
        teardown_scene(&mut host);
        if let Some((view, _)) = host.pane.take() {
            remove(view);
        }
        if let Some(view) = host.color_view.take() {
            remove(view);
        }
        for surface in host.surfaces.into_values() {
            remove(surface.view);
        }
    }

    unsafe fn sync_backdrop(host: &mut Host, gpui: Id, backdrop: &Backdrop, scale: f32) -> bool {
        let color_view = *host.color_view.get_or_insert_with(|| fill_view(gpui));
        if host.color != Some(backdrop.color) {
            set_layer_color(color_view, backdrop.color);
            host.color = Some(backdrop.color);
        }

        let desired_key = backdrop.media.as_ref().map(|m| match m {
            BackdropMedia::Image(p) => MediaKey::Image(p.to_path_buf()),
            BackdropMedia::Animated(img) => MediaKey::Animated(img.id),
            BackdropMedia::Video { path, .. } => MediaKey::Video(path.to_path_buf()),
        });

        let media_changed = host.media_key != desired_key;
        if media_changed {
            teardown_media(host);
            match &backdrop.media {
                Some(BackdropMedia::Image(path)) => {
                    install_static_image(host, gpui, path);
                }
                Some(BackdropMedia::Animated(render_image)) => {
                    install_animated_image(host, gpui, render_image);
                }
                Some(BackdropMedia::Video { path, blur_sigma }) => {
                    install_video(host, gpui, path, *blur_sigma);
                }
                None => {}
            }
            host.media_key = desired_key;
        } else if let (Some(BackdropMedia::Video { blur_sigma, .. }), Some(video)) =
            (&backdrop.media, host.video.as_mut())
        {
            if (video.blur_sigma - *blur_sigma).abs() > f32::EPSILON {
                apply_video_blur(video, *blur_sigma);
            }
        }

        if let Some(dim_view) = host.dim_view {
            if host.dim != Some(backdrop.dim) {
                set_layer_color(dim_view, backdrop.dim);
                host.dim = Some(backdrop.dim);
            }
        }

        let under = (host.scene.is_some(), host.pane.is_some());
        sync_pane(host, gpui, backdrop.pane.as_ref());
        match backdrop.scene {
            Some(corner) => {
                let scene = host
                    .scene
                    .get_or_insert_with(|| install_scene(gpui, corner));
                if scene.scale != scale {
                    let _: () = msg_send![scene.layer, setContentsScale: scale as f64];
                    scene.scale = scale;
                }
            }
            None => teardown_scene(host),
        }
        if media_changed || (host.scene.is_some(), host.pane.is_some()) != under {
            // New views land right under GPUI's; put the scene and the glass
            // back above them, in that order.
            let parent: Id = msg_send![gpui, superview];
            let scene = host.scene.iter().map(|scene| scene.view);
            for view in scene.chain(host.surfaces.values().map(|surface| surface.view)) {
                let _: () =
                    msg_send![parent, addSubview: view positioned: NS_WINDOW_BELOW relativeTo: gpui];
            }
        }
        media_changed
    }

    unsafe fn sync_pane(host: &mut Host, gpui: Id, style: Option<&GlassStyle>) {
        let current = host.pane.as_ref().map(|(_, style)| style);
        if current == style {
            return;
        }
        if let Some((view, _)) = host.pane.take() {
            remove(view);
        }
        let (Some(style), Some(class)) = (style, glass_class()) else {
            return;
        };
        let parent: Id = msg_send![gpui, superview];
        let view: Id = msg_send![class, alloc];
        let view: Id = msg_send![view, initWithFrame: bounds_of(parent)];
        let _: () =
            msg_send![view, setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE];
        apply_glass_style(view, style);
        let _: () =
            msg_send![parent, addSubview: view positioned: NS_WINDOW_BELOW relativeTo: gpui];
        host.pane = Some((view, style.clone()));
    }

    unsafe fn install_static_image(host: &mut Host, gpui: Id, path: &Path) {
        let image: Id = msg_send![class!(NSImage), alloc];
        let image: Id = msg_send![image, initWithContentsOfFile: nsstring(&path.to_string_lossy())];
        if !image.is_null() {
            let view = fill_view(gpui);
            let layer: Id = msg_send![view, layer];
            let _: () = msg_send![layer, setContents: image];
            let _: () = msg_send![layer, setContentsGravity: nsstring("resizeAspectFill")];
            let _: () = msg_send![layer, setMasksToBounds: YES];
            let _: () = msg_send![image, release];
            host.image_view = Some(view);
            host.dim_view = Some(fill_view(gpui));
        }
    }

    /// Creates a `CGImage` from a single BGRA frame of a GPUI `RenderImage`.
    unsafe fn cgimage_from_frame(render_image: &RenderImage, frame_index: usize) -> *const c_void {
        let Some(bytes) = render_image.as_bytes(frame_index) else {
            return std::ptr::null();
        };
        let sz = render_image.size(frame_index);
        let w = sz.width.0 as usize;
        let h = sz.height.0 as usize;
        if w == 0 || h == 0 || bytes.len() < w * h * 4 {
            return std::ptr::null();
        }
        // Premultiply RGB by alpha in case the GIF/WebP has transparency.
        let mut premul = Vec::with_capacity(w * h * 4);
        for px in bytes[..w * h * 4].as_chunks::<4>().0 {
            let a = px[3] as u16;
            if a == 255 {
                premul.extend_from_slice(px);
            } else {
                premul.push(((px[0] as u16 * a + 127) / 255) as u8);
                premul.push(((px[1] as u16 * a + 127) / 255) as u8);
                premul.push(((px[2] as u16 * a + 127) / 255) as u8);
                premul.push(px[3]);
            }
        }
        let cf_data = CFDataCreate(std::ptr::null(), premul.as_ptr(), premul.len() as isize);
        if cf_data.is_null() {
            return std::ptr::null();
        }
        let provider = CGDataProviderCreateWithCFData(cf_data);
        CFRelease(cf_data);
        if provider.is_null() {
            return std::ptr::null();
        }
        let space = CGColorSpaceCreateDeviceRGB();
        let cg = CGImageCreate(
            w,
            h,
            8,
            32,
            w * 4,
            space,
            BITMAP_BGRA_PREMULTIPLIED,
            provider,
            std::ptr::null(),
            true,
            0,
        );
        CGColorSpaceRelease(space);
        CGDataProviderRelease(provider);
        cg
    }

    unsafe fn install_animated_image(host: &mut Host, gpui: Id, render_image: &RenderImage) {
        let count = render_image.frame_count();
        if count == 0 {
            return;
        }
        let mut cg_images: Vec<*const c_void> = Vec::with_capacity(count);
        let mut delays: Vec<Duration> = Vec::with_capacity(count);
        for i in 0..count {
            let cg = cgimage_from_frame(render_image, i);
            if !cg.is_null() {
                cg_images.push(cg);
                let d = Duration::from(render_image.delay(i));
                delays.push(if d.is_zero() {
                    Duration::from_millis(100)
                } else {
                    d.max(Duration::from_millis(20))
                });
            }
        }
        if cg_images.is_empty() {
            return;
        }

        // Use a dedicated layer-hosting NSView (`setLayer:` before `setWantsLayer:YES`)
        // and advance `layer.contents` via a main-runloop timer instead of a
        // `CAKeyframeAnimation`: AppKit never resets a hosted layer's contents,
        // `WindowServer` only holds one active texture at a time, and playback
        // resumes reliably after sleep, occlusion, space switches, and resize.
        let parent: Id = msg_send![gpui, superview];
        let frame = bounds_of(parent);
        let layer: Id = msg_send![class!(CALayer), layer];
        let _: () = msg_send![layer, setFrame: frame];
        let _: () = msg_send![layer, setContents: cg_images[0]];
        let _: () = msg_send![layer, setContentsGravity: nsstring("resizeAspectFill")];
        let _: () = msg_send![layer, setMasksToBounds: YES];
        let _: Id = msg_send![layer, retain];

        let view: Id = msg_send![class!(NSView), alloc];
        let view: Id = msg_send![view, initWithFrame: frame];
        let _: () =
            msg_send![view, setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE];
        let _: () = msg_send![view, setLayer: layer];
        let _: () = msg_send![view, setWantsLayer: YES];
        let _: () =
            msg_send![parent, addSubview: view positioned: NS_WINDOW_BELOW relativeTo: gpui];

        let first_delay = delays[0];
        host.animated = Some(AnimatedBackdrop {
            view,
            layer,
            frames: cg_images,
            delays,
            current: 0,
            next_frame_at: Instant::now() + first_delay,
        });
        host.dim_view = Some(fill_view(gpui));
    }

    unsafe fn make_blur_filters(blur_sigma: f32) -> Id {
        if blur_sigma <= 0.0 {
            return NIL;
        }
        let filter: Id = msg_send![class!(CIFilter), filterWithName: nsstring("CIGaussianBlur")];
        if filter.is_null() {
            return NIL;
        }
        let _: () = msg_send![filter, setDefaults];
        let radius: Id = msg_send![class!(NSNumber), numberWithDouble: blur_sigma as f64];
        let _: () = msg_send![filter, setValue: radius forKey: nsstring("inputRadius")];
        msg_send![class!(NSArray), arrayWithObject: filter]
    }

    unsafe fn apply_video_blur(video: &mut VideoBackdrop, blur_sigma: f32) {
        let clip_bounds = bounds_of(video.clip_view);
        // Expand the video layer beyond the clipped container so Gaussian blur
        // never feathers the window edges into transparency.
        let pad = if blur_sigma > 0.0 {
            (blur_sigma as f64 * 2.5).ceil()
        } else {
            0.0
        };
        let frame = CGRect {
            x: -pad,
            y: -pad,
            w: clip_bounds.w + pad * 2.0,
            h: clip_bounds.h + pad * 2.0,
        };
        let _: () = msg_send![video.video_view, setFrame: frame];
        let filters = make_blur_filters(blur_sigma);
        let _: () = msg_send![video.player_layer, setFilters: filters];
        video.blur_sigma = blur_sigma;
    }

    unsafe fn install_video(host: &mut Host, gpui: Id, path: &Path, blur_sigma: f32) {
        let url: Id =
            msg_send![class!(NSURL), fileURLWithPath: nsstring(&path.to_string_lossy())];
        if url.is_null() {
            return;
        }
        let item: Id = msg_send![class!(AVPlayerItem), playerItemWithURL: url];
        if item.is_null() {
            return;
        }
        let player: Id = msg_send![class!(AVQueuePlayer), alloc];
        let player: Id = msg_send![player, init];
        let _: () = msg_send![player, setMuted: YES];
        let _: () = msg_send![player, setAutomaticallyWaitsToMinimizeStalling: NO];

        let looper: Id =
            msg_send![class!(AVPlayerLooper), playerLooperWithPlayer: player templateItem: item];
        if looper.is_null() {
            let _: () = msg_send![player, release];
            return;
        }
        let _: Id = msg_send![looper, retain];

        let player_layer: Id = msg_send![class!(AVPlayerLayer), playerLayerWithPlayer: player];
        let _: () =
            msg_send![player_layer, setVideoGravity: AVLayerVideoGravityResizeAspectFill];

        let clip_view = fill_view(gpui);
        let clip_layer: Id = msg_send![clip_view, layer];
        let _: () = msg_send![clip_layer, setMasksToBounds: YES];

        let video_view: Id = msg_send![class!(NSView), alloc];
        let video_view: Id = msg_send![video_view, initWithFrame: bounds_of(clip_view)];
        let _: () = msg_send![
            video_view,
            setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE
        ];
        let _: () = msg_send![video_view, setLayer: player_layer];
        let _: () = msg_send![video_view, setWantsLayer: YES];
        let _: () = msg_send![video_view, setLayerUsesCoreImageFilters: YES];
        let _: () = msg_send![clip_view, addSubview: video_view];

        let mut video = VideoBackdrop {
            clip_view,
            video_view,
            player_layer,
            player,
            looper,
            blur_sigma: -1.0,
        };
        apply_video_blur(&mut video, blur_sigma);
        let _: () = msg_send![player, play];

        host.video = Some(video);
        host.dim_view = Some(fill_view(gpui));
    }

    unsafe fn apply_glass_style(view: Id, style: &GlassStyle) {
        let _: () = msg_send![view, setCornerRadius: f32::from(style.radius) as f64];
        let tint = style.tint.map(|c| nscolor(c)).unwrap_or(NIL);
        let _: () = msg_send![view, setTintColor: tint];
        // NSGlassEffectViewStyleRegular = 0, Clear = 1.
        let _: () = msg_send![view, setStyle: style.clear as isize];
        // Follow the app's scheme, which can differ from the system's.
        let name = if style.dark {
            "NSAppearanceNameDarkAqua"
        } else {
            "NSAppearanceNameAqua"
        };
        let appearance: Id = msg_send![class!(NSAppearance), appearanceNamed: nsstring(name)];
        let _: () = msg_send![view, setAppearance: appearance];
    }

    /// Puts a glass surface under `bounds` (window coordinates) for this frame.
    pub fn glass_place(
        window: &Window,
        key: SharedString,
        bounds: Bounds<Pixels>,
        style: &GlassStyle,
    ) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        let Some(class) = glass_class() else {
            return;
        };
        HOSTS.with_borrow_mut(|hosts| {
            let Some(host) = hosts.get_mut(&(gpui as usize)) else {
                return;
            };
            unsafe {
                let parent: Id = msg_send![gpui, superview];
                let height = bounds_of(parent).h;
                let frame = CGRect {
                    x: f32::from(bounds.origin.x) as f64,
                    y: height - f32::from(bounds.origin.y + bounds.size.height) as f64,
                    w: f32::from(bounds.size.width) as f64,
                    h: f32::from(bounds.size.height) as f64,
                };
                let surface = host.surfaces.entry(key.clone()).or_insert_with(|| {
                    let view: Id = msg_send![class, alloc];
                    let view: Id = msg_send![view, initWithFrame: frame];
                    let _: () = msg_send![parent, addSubview: view positioned: NS_WINDOW_BELOW relativeTo: gpui];
                    Surface {
                        view,
                        frame,
                        style: GlassStyle {
                            radius: Pixels::from(-1.),
                            tint: None,
                            clear: false,
                            dark: false,
                        },
                        alpha: 1.,
                        hidden: false,
                    }
                });
                if surface.alpha != host.fade {
                    let _: () = msg_send![surface.view, setAlphaValue: host.fade as f64];
                    surface.alpha = host.fade;
                }
                if surface.frame != frame {
                    let _: () = msg_send![surface.view, setFrame: frame];
                    surface.frame = frame;
                }
                if surface.hidden {
                    let _: () = msg_send![surface.view, setHidden: false as BOOL];
                    surface.hidden = false;
                }
                if surface.style != *style {
                    apply_glass_style(surface.view, style);
                    surface.style = style.clone();
                }
            }
            host.seen.insert(key);
        });
    }

    /// Opacity for the surfaces placed after this call, until the next one:
    /// GPUI's own `opacity` doesn't reach native views.
    pub fn glass_fade(window: &Window, alpha: f32) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        HOSTS.with_borrow_mut(|hosts| {
            if let Some(host) = hosts.get_mut(&(gpui as usize)) {
                host.fade = alpha.clamp(0., 1.);
            }
        });
    }

    /// Hides surfaces that weren't placed this frame (page changed, sidebar closed).
    pub fn glass_end(window: &Window) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        HOSTS.with_borrow_mut(|hosts| {
            let Some(host) = hosts.get_mut(&(gpui as usize)) else {
                return;
            };
            for (key, surface) in host.surfaces.iter_mut() {
                if !surface.hidden && !host.seen.contains(key) {
                    unsafe {
                        let _: () = msg_send![surface.view, setHidden: YES];
                    }
                    surface.hidden = true;
                }
            }
        });
    }

    /// Tears down and removes native glass views for a closing window.
    pub fn glass_cleanup(window: &Window) {
        let Some(gpui) = gpui_view(window) else {
            return;
        };
        HOSTS.with_borrow_mut(|hosts| {
            if let Some(host) = hosts.remove(&(gpui as usize)) {
                unsafe { teardown(host) };
                sync_anim_timer(hosts, true);
            }
        });
    }
}
