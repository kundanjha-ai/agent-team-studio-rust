//! The window's title bar: the theme's page colour and no name (the page shows it), with the Studio's own icon.
//! Windows still makes the bar, so its buttons, dragging and snapping stay. Windows 10 and older keep their own colour.

/// The Studio's picture (assets/icon.svg), drawn at any size: red, green, blue, alpha for each dot.
#[cfg(feature = "window")]
fn picture(size: u32) -> Vec<u8> {
    const DOTS: [(f32, f32, f32); 4] = [(16., 16., 4.), (16., 7., 2.6), (8., 22., 2.6), (24., 22., 2.6)];
    let away = |x: f32, y: f32| (x * x + y * y).sqrt();
    let box_ = |x: f32, y: f32| away(((x - 16.).abs() - 9.).max(0.), ((y - 16.).abs() - 9.).max(0.)) <= 7.;
    let white = |x: f32, y: f32| {
        DOTS.iter().any(|&(a, b, r)| {
            let (dx, dy) = (a - 16., b - 16.);
            let t = (((x - 16.) * dx + (y - 16.) * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
            away(x - a, y - b) <= r || away(x - 16. - t * dx, y - 16. - t * dy) <= 1.
        })
    };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for i in 0..size * size {
        // 4 x 4 points in each dot make smooth edges
        let (mut full, mut light) = (0u32, 0u32);
        for k in 0..16 {
            let at = |p: u32, q: u32| (p as f32 + (q as f32 + 0.5) / 4.) * 32. / size as f32;
            let (x, y) = (at(i % size, k % 4), at(i / size, k / 4));
            if box_(x, y) {
                full += 1;
                light += u32::from(white(x, y));
            }
        }
        let mix = |c: u32| ((c * (full - light) + 255 * light) / full.max(1)) as u8;
        out.extend([mix(0x6e), mix(0x7b), mix(0xff), (255 * full / 16) as u8]);
    }
    out
}

#[cfg(feature = "window")]
pub fn icon(size: u32) -> Option<tao::window::Icon> {
    tao::window::Icon::from_rgba(picture(size), size, size).ok()
}

#[cfg(all(windows, feature = "window"))]
static WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Once, when the window is made: hides the name in the bar. The taskbar and Alt+Tab still show it.
#[cfg(all(windows, feature = "window"))]
pub fn set_up(hwnd: isize) {
    use windows_sys::Win32::UI::Controls::{SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION};
    WINDOW.store(hwnd, std::sync::atomic::Ordering::SeqCst);
    let o = WTA_OPTIONS { dwFlags: WTNCA_NODRAWCAPTION, dwMask: WTNCA_NODRAWCAPTION };
    // SAFETY: hwnd is this program's window, and the pointer and size are those of `o`.
    unsafe { SetWindowThemeAttribute(hwnd as _, WTA_NONCLIENT, (&raw const o).cast(), size_of::<WTA_OPTIONS>() as u32) };
    paint();
}

/// The bar in the colour of the theme in use, and light or dark buttons to go with it. Does nothing without a window.
pub fn paint() {
    #[cfg(all(windows, feature = "window"))]
    {
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        let hwnd = WINDOW.load(std::sync::atomic::Ordering::SeqCst);
        if hwnd == 0 {
            return;
        }
        let rgb = crate::web::page_color();
        let dark = u32::from(rgb >> 16 < 0x80);
        let bgr = rgb.swap_bytes() >> 8;
        for (what, v) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, dark), (DWMWA_CAPTION_COLOR, bgr)] {
            // SAFETY: both settings are 4 bytes; an old Windows that doesn't know one only returns an error.
            unsafe { DwmSetWindowAttribute(hwnd as _, what as u32, (&raw const v).cast(), 4) };
        }
    }
}

#[cfg(all(test, feature = "window"))]
#[test]
fn picture_is_drawn() {
    let (p, at) = (picture(32), |x: usize, y: usize| (y * 32 + x) * 4);
    assert_eq!(p.len(), 32 * 32 * 4);
    assert_eq!(p[at(0, 0) + 3], 0, "the corners are see-through");
    assert_eq!(p[at(16, 16)..][..4], [255, 255, 255, 255], "a white dot in the middle");
    assert_eq!(p[at(3, 16)..][..4], [0x6e, 0x7b, 0xff, 255], "on blue");
}
