//! The QML singletons that serve drawings, `Icons`, `Glyphs`, `QrCodes` and
//! `Logo` the path data of the icons (`crate::icons`), the button glyphs
//! (`crate::glyphs`), the codes for a phone (`crate::qr_codes`) and the logo (`crate::logo`), the enums of a controller,
//! `Controller`. The crate's unsafe code is here, in `crate::panels_bridge`,
//! `crate::text_entry_bridge` and in `init`.

#![allow(unsafe_code)]

#[cxx_qt::bridge]
pub mod ffi {
    // SAFETY: types from cxx-qt-lib, declared with the headers that define
    // them.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    // Reached in QML as `Controller.<value>`; value names are unique across the
    // enums.
    #[qml_element]
    qnamespace!("bathynomos::Controller");

    /// A button of the player's controller, by its place.
    #[qenum]
    #[namespace = "bathynomos::Controller"]
    enum ControllerButton {
        BottomButton,
        RightButton,
        TopButton,
        LeftButton,
        L1Button,
        R1Button,
        L2Button,
        R2Button,
        L3Button,
        R3Button,
        SelectButton,
        StartButton,
        DpadUpButton,
        DpadDownButton,
        DpadLeftButton,
        DpadRightButton,
        HomeButton,
        L4Button,
        R4Button,
        L5Button,
        R5Button,
    }

    /// The labels printed on the face buttons of a controller; `Position` when
    /// they are unknown, and `Remote` for the remote of a television, which
    /// the hints draw no button of. The shell asserts that the others match
    /// `bathynomos_shell_v1.button_labels`.
    #[qenum]
    #[namespace = "bathynomos::Controller"]
    enum ButtonLabels {
        Position,
        Xbox,
        PlayStation,
        Nintendo,
        Remote,
    }

    /// The direction of a move that reached an edge; `InPlace` for a press
    /// with nothing to do.
    #[qenum]
    #[namespace = "bathynomos::Controller"]
    enum Direction {
        Up,
        Down,
        Left,
        Right,
        InPlace,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and
    // implemented in Rust in this file.
    #[auto_cxx_name]
    #[namespace = "bathynomos"]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, view_box_size, READ = view_box_size, CONSTANT)]
        type Icons = super::IconsRust;

        /// The width and height of every icon's view box.
        fn view_box_size(self: &Icons) -> i32;

        /// The SVG path data of a Phosphor icon; empty for an icon
        /// that is not vendored.
        #[qinvokable]
        fn path(self: &Icons, name: &QString) -> QString;

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, margin, READ = margin, CONSTANT)]
        #[qproperty(i32, drawing_size, READ = drawing_size, CONSTANT)]
        type Glyphs = super::GlyphsRust;

        /// The margin around every glyph's drawing.
        fn margin(self: &Glyphs) -> i32;

        /// The width and height of every glyph's drawing.
        fn drawing_size(self: &Glyphs) -> i32;

        /// The SVG path data of a Kenney glyph; empty for a glyph that is
        /// not vendored.
        #[qinvokable]
        #[cxx_name = "path"]
        fn glyph_path(self: &Glyphs, name: &QString) -> QString;

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type QrCodes = super::QrCodesRust;

        /// The squares on each side of the code of a text, with its margin; 0 for a text
        /// that no code can hold.
        #[qinvokable]
        #[cxx_name = "size"]
        fn code_size(self: &QrCodes, text: &QString) -> i32;

        /// The SVG path data of its dark squares, each a unit wide.
        #[qinvokable]
        #[cxx_name = "path"]
        fn code_path(self: &QrCodes, text: &QString) -> QString;

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(f64, height, READ = height, CONSTANT)]
        #[qproperty(f64, ball_radius, READ = ball_radius, CONSTANT)]
        #[qproperty(QString, eye_color, READ = eye_color, CONSTANT)]
        #[qproperty(QString, antennae, READ = antennae, CONSTANT)]
        #[qproperty(f64, leg_width, READ = leg_width, CONSTANT)]
        #[qproperty(f64, antenna_width, READ = antenna_width, CONSTANT)]
        #[qproperty(i32, curl_poses, READ = curl_poses, CONSTANT)]
        type Logo = super::LogoRust;

        /// The height of the capitals in the units of the drawing.
        fn height(self: &Logo) -> f64;

        /// The radius of the ball that is the O, in the same units.
        fn ball_radius(self: &Logo) -> f64;

        /// The colour of the eye.
        fn eye_color(self: &Logo) -> QString;

        /// The width of the name for capitals of `pixels`, in the units of the drawing.
        #[qinvokable]
        fn width(self: &Logo, pixels: f64) -> f64;

        /// Where the middle of its ball is, in the same units.
        #[qinvokable]
        fn middle(self: &Logo, pixels: f64) -> f64;

        /// The SVG path data of its letters.
        #[qinvokable]
        fn letters(self: &Logo, pixels: f64) -> QString;

        /// That of its ball and of the eye in it, `shut` from 0 to 1 (`crate::logo`).
        #[qinvokable]
        fn ball(self: &Logo, pixels: f64, shut: f64) -> QString;
        #[qinvokable]
        fn eye(self: &Logo, pixels: f64, shut: f64) -> QString;

        /// Those of the woodlouse as it walks, for `time` seconds.
        #[qinvokable]
        fn walking(self: &Logo, shut: f64) -> QString;
        #[qinvokable]
        fn walking_eye(self: &Logo, shut: f64) -> QString;
        #[qinvokable]
        fn legs(self: &Logo, time: f64) -> QString;
        fn antennae(self: &Logo) -> QString;

        /// The widths of the strokes of its legs and antennae.
        fn leg_width(self: &Logo) -> f64;
        fn antenna_width(self: &Logo) -> f64;

        /// That of a pose in which it rolls up, from 1 to `curlPoses`.
        #[qinvokable]
        fn curl(self: &Logo, pose: i32) -> QString;
        fn curl_poses(self: &Logo) -> i32;
    }
}

pub use ffi::{ButtonLabels, ControllerButton, Direction};

use std::fmt;

use cxx_qt_lib::QString;

use crate::{glyphs, icons, logo, qr_codes};

// By number: cxx-qt derives nothing for its enums.
impl fmt::Debug for ControllerButton {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ControllerButton({})", self.repr)
    }
}

impl fmt::Debug for Direction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Direction({})", self.repr)
    }
}

#[derive(Default)]
pub struct IconsRust;

impl ffi::Icons {
    fn view_box_size(&self) -> i32 {
        icons::VIEW_BOX_SIZE
    }

    fn path(&self, name: &QString) -> QString {
        icons::path(&name.to_string())
            .map(QString::from)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub struct GlyphsRust;

impl ffi::Glyphs {
    fn margin(&self) -> i32 {
        glyphs::MARGIN
    }

    fn drawing_size(&self) -> i32 {
        glyphs::DRAWING_SIZE
    }

    fn glyph_path(&self, name: &QString) -> QString {
        glyphs::path(&name.to_string())
            .map(QString::from)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub struct QrCodesRust;

impl ffi::QrCodes {
    fn code_size(&self, text: &QString) -> i32 {
        qr_codes::draw(&text.to_string())
            .and_then(|drawing| i32::try_from(drawing.size).ok())
            .unwrap_or_default()
    }

    fn code_path(&self, text: &QString) -> QString {
        data(qr_codes::draw(&text.to_string()).map(|drawing| drawing.path))
    }
}

#[derive(Default)]
pub struct LogoRust;

impl ffi::Logo {
    fn height(&self) -> f64 {
        logo::HEIGHT
    }

    fn ball_radius(&self) -> f64 {
        logo::BALL_RADIUS
    }

    fn eye_color(&self) -> QString {
        data(logo::eye_color())
    }

    fn width(&self, pixels: f64) -> f64 {
        logo::width(logo::Size::of(pixels)).unwrap_or_default()
    }

    fn middle(&self, pixels: f64) -> f64 {
        logo::middle(logo::Size::of(pixels)).unwrap_or_default()
    }

    fn letters(&self, pixels: f64) -> QString {
        data(logo::letters(logo::Size::of(pixels)))
    }

    fn ball(&self, pixels: f64, shut: f64) -> QString {
        data(logo::ball(logo::Size::of(pixels), shut))
    }

    fn eye(&self, pixels: f64, shut: f64) -> QString {
        data(logo::eye(logo::Size::of(pixels), shut))
    }

    fn walking(&self, shut: f64) -> QString {
        data(logo::walking(shut))
    }

    fn walking_eye(&self, shut: f64) -> QString {
        data(logo::walking_eye(shut))
    }

    fn legs(&self, time: f64) -> QString {
        data(logo::legs(time))
    }

    fn antennae(&self) -> QString {
        data(logo::antennae())
    }

    fn leg_width(&self) -> f64 {
        logo::stroke_width("legs").unwrap_or_default()
    }

    fn antenna_width(&self) -> f64 {
        logo::stroke_width("antennae").unwrap_or_default()
    }

    fn curl(&self, pose: i32) -> QString {
        data(usize::try_from(pose).ok().and_then(logo::curl))
    }

    fn curl_poses(&self) -> i32 {
        i32::try_from(logo::curl_poses()).unwrap_or_default()
    }
}

/// Empty for a part that the files do not have.
fn data(path: Option<impl AsRef<str>>) -> QString {
    path.map(|path| QString::from(path.as_ref()))
        .unwrap_or_default()
}
