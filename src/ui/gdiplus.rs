use crate::model::DeviceKind;
use std::cell::Cell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleBold, FontStyleRegular, GdipAddPathArc, GdipAddPathLine,
    GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName,
    GdipCreateHICONFromBitmap, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill,
    GdipCreateStringFormat, GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily,
    GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDeleteStringFormat, GdipDisposeImage,
    GdipDrawArc, GdipDrawLine, GdipDrawPath, GdipDrawString, GdipFillEllipse, GdipFillPath,
    GdipFillRectangle, GdipGetImageGraphicsContext, GdipGraphicsClear, GdipSetPenEndCap,
    GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GdipSetStringFormatAlign,
    GdipSetStringFormatFlags, GdipSetStringFormatLineAlign, GdipSetStringFormatTrimming,
    GdipSetTextRenderingHint, GdipStartPathFigure, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpBitmap, GpBrush, GpFont, GpFontFamily, GpGraphics, GpImage, GpPath,
    GpPen, GpSolidFill, GpStringFormat, LineCapRound, PixelOffsetModeHighQuality, RectF,
    SmoothingModeAntiAlias, StringAlignmentCenter, StringAlignmentFar, StringAlignmentNear,
    StringFormatFlagsNoWrap, StringTrimmingEllipsisCharacter, StringTrimmingWord,
    TextRenderingHintAntiAliasGridFit, UnitPixel,
};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;

pub struct GdiPlusSession {
    token: usize,
}

impl GdiPlusSession {
    pub fn start() -> Result<Self, String> {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        unsafe {
            let status = GdiplusStartup(&mut token, &input, null_mut());
            if status != 0 {
                return Err(format!("GdiplusStartup failed ({status})"));
            }
        }
        Ok(Self { token })
    }
}

impl Drop for GdiPlusSession {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.token);
        }
    }
}

#[derive(Clone, Copy)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub struct BoxRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BoxRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

pub struct Canvas {
    gfx: *mut GpGraphics,
    font_family: Cell<*mut GpFontFamily>,
}

impl Canvas {
    fn from_raw(gfx: *mut GpGraphics) -> Self {
        unsafe {
            GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(gfx, PixelOffsetModeHighQuality);
            GdipSetTextRenderingHint(gfx, TextRenderingHintAntiAliasGridFit);
        }
        Self {
            gfx,
            font_family: Cell::new(null_mut()),
        }
    }

    fn ui_font_family(&self) -> *mut GpFontFamily {
        let cached = self.font_family.get();
        if !cached.is_null() {
            return cached;
        }
        let created = unsafe { create_ui_font_family() };
        self.font_family.set(created);
        created
    }

    pub fn clear(&self, argb: u32) {
        unsafe {
            GdipGraphicsClear(self.gfx, argb);
        }
    }

    pub fn fill_rect(&self, x: f32, y: f32, width: f32, height: f32, argb: u32) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        unsafe {
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                GdipFillRectangle(self.gfx, brush as *mut GpBrush, x, y, width, height);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    pub fn fill_rounded_rect(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        argb: u32,
    ) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        unsafe {
            let path = create_rounded_rect_path(x, y, width, height, radius);
            if path.is_null() {
                return;
            }
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.gfx, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    pub fn stroke_rounded_rect(&self, rect: BoxRect, radius: f32, stroke_width: f32, argb: u32) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        unsafe {
            let path = create_rounded_rect_path(rect.x, rect.y, rect.w, rect.h, radius);
            if path.is_null() {
                return;
            }
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb, stroke_width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawPath(self.gfx, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, stroke_width: f32, argb: u32) {
        unsafe {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb, stroke_width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawLine(self.gfx, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn fill_ellipse(&self, x: f32, y: f32, width: f32, height: f32, argb: u32) {
        unsafe {
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                GdipFillEllipse(self.gfx, brush as *mut GpBrush, x, y, width, height);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    pub fn draw_arc(
        &self,
        rect: BoxRect,
        start_angle: f32,
        sweep_angle: f32,
        stroke_width: f32,
        argb: u32,
    ) {
        unsafe {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb, stroke_width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawArc(
                    self.gfx,
                    pen,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    start_angle,
                    sweep_angle,
                );
                GdipDeletePen(pen);
            }
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        rect: BoxRect,
        size_px: f32,
        bold: bool,
        align_h: HAlign,
        argb: u32,
    ) {
        self.draw_text_inner(text, rect, size_px, bold, align_h, argb, false);
    }

    pub fn draw_text_wrapped(
        &self,
        text: &str,
        rect: BoxRect,
        size_px: f32,
        bold: bool,
        align_h: HAlign,
        argb: u32,
    ) {
        self.draw_text_inner(text, rect, size_px, bold, align_h, argb, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_inner(
        &self,
        text: &str,
        rect: BoxRect,
        size_px: f32,
        bold: bool,
        align_h: HAlign,
        argb: u32,
        wrap: bool,
    ) {
        let wide_text: Vec<u16> = OsStr::new(text).encode_wide().collect();
        if wide_text.is_empty() {
            return;
        }
        unsafe {
            let family = self.ui_font_family();
            if family.is_null() {
                return;
            }
            let style = if bold {
                FontStyleBold
            } else {
                FontStyleRegular
            };
            let mut font: *mut GpFont = null_mut();
            if GdipCreateFont(family, size_px, style, UnitPixel, &mut font) == 0 && !font.is_null()
            {
                let mut format: *mut GpStringFormat = null_mut();
                if GdipCreateStringFormat(0, 0, &mut format) == 0 && !format.is_null() {
                    if wrap {
                        GdipSetStringFormatTrimming(format, StringTrimmingWord);
                    } else {
                        GdipSetStringFormatFlags(format, StringFormatFlagsNoWrap);
                        GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
                    }
                    GdipSetStringFormatAlign(
                        format,
                        match align_h {
                            HAlign::Left => StringAlignmentNear,
                            HAlign::Center => StringAlignmentCenter,
                            HAlign::Right => StringAlignmentFar,
                        },
                    );
                    GdipSetStringFormatLineAlign(
                        format,
                        if wrap {
                            StringAlignmentNear
                        } else {
                            StringAlignmentCenter
                        },
                    );

                    let mut brush: *mut GpSolidFill = null_mut();
                    if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                        let layout = RectF {
                            X: rect.x,
                            Y: rect.y,
                            Width: rect.w,
                            Height: rect.h,
                        };
                        GdipDrawString(
                            self.gfx,
                            wide_text.as_ptr(),
                            wide_text.len() as i32,
                            font,
                            &layout,
                            format,
                            brush as *const GpBrush,
                        );
                        GdipDeleteBrush(brush as *mut GpBrush);
                    }
                    GdipDeleteStringFormat(format);
                }
                GdipDeleteFont(font);
            }
        }
    }

    pub fn draw_device_icon(&self, kind: DeviceKind, x: f32, y: f32, size: f32, argb: u32) {
        let stroke = (size * 0.085).max(1.3);
        match kind {
            DeviceKind::Mouse => {
                let mw = size * 0.56;
                let mh = size * 0.84;
                let mx = x + (size - mw) * 0.5;
                let my = y + (size - mh) * 0.5;
                self.stroke_rounded_rect(BoxRect::new(mx, my, mw, mh), mw * 0.48, stroke, argb);
                let cx = x + size * 0.5;
                self.draw_line(cx, my + mh * 0.22, cx, my + mh * 0.42, stroke * 1.15, argb);
            }
            DeviceKind::Keyboard => {
                let kw = size * 0.90;
                let kh = size * 0.56;
                let kx = x + (size - kw) * 0.5;
                let ky = y + (size - kh) * 0.5;
                self.stroke_rounded_rect(BoxRect::new(kx, ky, kw, kh), size * 0.14, stroke, argb);
                let dot = (size * 0.095).max(1.5);
                let row1_y = ky + kh * 0.28;
                let row2_y = ky + kh * 0.56;
                let dot_w = dot * 1.1;
                let span = kw * 0.68 - dot_w;
                for idx in 0..4 {
                    let dx = kx + kw * 0.16 + span * (idx as f32 / 3.0);
                    self.fill_rounded_rect(dx, row1_y, dot_w, dot, dot * 0.3, argb);
                }
                self.fill_rounded_rect(kx + kw * 0.22, row2_y, kw * 0.56, dot, dot * 0.4, argb);
            }
            DeviceKind::Headset => {
                let aw = size * 0.72;
                let ah = size * 0.70;
                let ax = x + (size - aw) * 0.5;
                let ay = y + size * 0.12;
                self.draw_arc(BoxRect::new(ax, ay, aw, ah), 180.0, 180.0, stroke, argb);
                let cup_w = size * 0.18;
                let cup_h = size * 0.34;
                let cup_y = y + size * 0.48;
                self.fill_rounded_rect(ax - cup_w * 0.2, cup_y, cup_w, cup_h, cup_w * 0.45, argb);
                self.fill_rounded_rect(
                    ax + aw - cup_w * 0.8,
                    cup_y,
                    cup_w,
                    cup_h,
                    cup_w * 0.45,
                    argb,
                );
            }
            DeviceKind::Gamepad => {
                let gw = size * 0.88;
                let gh = size * 0.56;
                let gx = x + (size - gw) * 0.5;
                let gy = y + (size - gh) * 0.5;
                self.stroke_rounded_rect(BoxRect::new(gx, gy, gw, gh), gh * 0.45, stroke, argb);
                let cy = gy + gh * 0.5;
                self.draw_line(gx + gw * 0.20, cy, gx + gw * 0.36, cy, stroke, argb);
                self.draw_line(
                    gx + gw * 0.28,
                    cy - gh * 0.16,
                    gx + gw * 0.28,
                    cy + gh * 0.16,
                    stroke,
                    argb,
                );
                let btn = (size * 0.11).max(2.0);
                self.fill_ellipse(gx + gw * 0.64, cy - btn * 0.9, btn, btn, argb);
                self.fill_ellipse(gx + gw * 0.74, cy + btn * 0.1, btn, btn, argb);
            }
            DeviceKind::Other => {
                let bw = size * 0.52;
                let bh = size * 0.78;
                let bx = x + (size - bw) * 0.5;
                let by = y + size * 0.16;
                self.stroke_rounded_rect(BoxRect::new(bx, by, bw, bh), size * 0.12, stroke, argb);
                self.fill_rounded_rect(
                    x + size * 0.38,
                    y + size * 0.06,
                    size * 0.24,
                    size * 0.10,
                    size * 0.04,
                    argb,
                );
            }
        }
    }

    pub fn draw_refresh_icon(&self, x: f32, y: f32, size: f32, argb: u32) {
        let stroke = (size * 0.11).max(1.4);
        let pad = size * 0.18;
        let d = size - pad * 2.0;
        let cx = x + pad + d * 0.5;
        let cy = y + pad + d * 0.5;
        let r = d * 0.5;
        self.draw_arc(
            BoxRect::new(x + pad, y + pad, d, d),
            -40.0,
            290.0,
            stroke,
            argb,
        );
        let angle = (-40.0_f32).to_radians();
        let tip_x = cx + r * angle.cos();
        let tip_y = cy + r * angle.sin();
        let arm = size * 0.20;
        self.draw_line(
            tip_x,
            tip_y,
            tip_x - arm * 0.95,
            tip_y + arm * 0.05,
            stroke,
            argb,
        );
        self.draw_line(
            tip_x,
            tip_y,
            tip_x - arm * 0.05,
            tip_y - arm * 0.95,
            stroke,
            argb,
        );
    }

    pub fn draw_bolt_icon(&self, x: f32, y: f32, size: f32, argb: u32) {
        unsafe {
            let mut path: *mut GpPath = null_mut();
            if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
                return;
            }
            GdipStartPathFigure(path);
            let pts = [
                (x + size * 0.58, y + size * 0.06),
                (x + size * 0.20, y + size * 0.55),
                (x + size * 0.48, y + size * 0.55),
                (x + size * 0.38, y + size * 0.94),
                (x + size * 0.80, y + size * 0.44),
                (x + size * 0.52, y + size * 0.44),
            ];
            for idx in 0..pts.len() {
                let (x1, y1) = pts[idx];
                let (x2, y2) = pts[(idx + 1) % pts.len()];
                GdipAddPathLine(path, x1, y1, x2, y2);
            }
            GdipClosePathFigure(path);
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.gfx, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let family = self.font_family.get();
            if !family.is_null() {
                GdipDeleteFontFamily(family);
            }
            GdipDeleteGraphics(self.gfx);
        }
    }
}

pub fn render_to_pargb_surface<F>(width: i32, height: i32, bits: *mut u8, draw: F)
where
    F: FnOnce(&Canvas),
{
    if width <= 0 || height <= 0 || bits.is_null() {
        return;
    }
    unsafe {
        let mut bitmap: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PIXEL_FORMAT_32BPP_PARGB,
            bits,
            &mut bitmap,
        ) != 0
            || bitmap.is_null()
        {
            return;
        }
        let mut gfx: *mut GpGraphics = null_mut();
        if GdipGetImageGraphicsContext(bitmap as *mut GpImage, &mut gfx) == 0 && !gfx.is_null() {
            let canvas = Canvas::from_raw(gfx);
            draw(&canvas);
        }
        GdipDisposeImage(bitmap as *mut GpImage);
    }
}

pub fn render_rgba_icon<F>(size: i32, draw: F) -> Option<HICON>
where
    F: FnOnce(&Canvas, f32),
{
    let dim = size.max(16);
    unsafe {
        let mut bitmap: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(dim, dim, 0, PIXEL_FORMAT_32BPP_PARGB, null(), &mut bitmap)
            != 0
            || bitmap.is_null()
        {
            return None;
        }
        let mut gfx: *mut GpGraphics = null_mut();
        let mut hicon: HICON = null_mut();
        if GdipGetImageGraphicsContext(bitmap as *mut GpImage, &mut gfx) == 0 && !gfx.is_null() {
            {
                let canvas = Canvas::from_raw(gfx);
                canvas.clear(0x0000_0000);
                draw(&canvas, dim as f32);
            }
            let _ = GdipCreateHICONFromBitmap(bitmap, &mut hicon);
        }
        GdipDisposeImage(bitmap as *mut GpImage);
        if hicon.is_null() {
            None
        } else {
            Some(hicon)
        }
    }
}

unsafe fn create_rounded_rect_path(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    let r = radius.min(width * 0.5).min(height * 0.5).max(0.5);
    let d = r * 2.0;
    GdipStartPathFigure(path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + width - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + width - d, y + height - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + height - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn create_ui_font_family() -> *mut GpFontFamily {
    for name in ["Microsoft YaHei UI", "Segoe UI", "Arial"] {
        let wide: Vec<u16> = OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut family: *mut GpFontFamily = null_mut();
        if GdipCreateFontFamilyFromName(wide.as_ptr(), null_mut(), &mut family) == 0
            && !family.is_null()
        {
            return family;
        }
    }
    null_mut()
}
