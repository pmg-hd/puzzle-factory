//! Built-in vector icons.
//!
//! Every icon is a few SVG-style paths on a 24 x 24 grid. They are rasterised
//! at the exact pixel size they are shown at and stored in the font atlas, so
//! each one costs a single quad and stays crisp at any scale.

use zeno::{Cap, Command, Join, Mask, PathData, Placement, Stroke, Style, Transform};

enum Shape {
    /// Outline with round caps and joins.
    Line(&'static str),
    /// Thinner outline for details.
    Thin(&'static str),
    Fill(&'static str),
    /// Erases what the previous shapes drew.
    Cut(&'static str),
    /// Erases along an outline.
    CutLine(&'static str),
}

use Shape::{Cut, CutLine, Fill, Line, Thin};

const LINE_WIDTH: f32 = 2.1;
const THIN_WIDTH: f32 = 1.6;
const GRID: f32 = 24.0;

macro_rules! icons {
    ($($name:ident [$($shape:expr),* $(,)?])*) => {
        /// A built-in vector icon.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon {
            $($name,)*
        }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name,)*];

            pub fn name(self) -> &'static str {
                match self { $(Icon::$name => stringify!($name),)* }
            }

            fn shapes(self) -> &'static [Shape] {
                match self { $(Icon::$name => &[$($shape),*],)* }
            }
        }
    };
}

icons! {
    // Machine controls.
    Play [
        Fill("M8 5.2 L18.6 12 L8 18.8 Z"),
        Line("M8 5.2 L18.6 12 L8 18.8 Z"),
    ]
    Stop [
        Fill("M7 7 H17 V17 H7 Z"),
        Line("M7 7 H17 V17 H7 Z"),
    ]
    Pause [
        Fill("M7.2 6 H8.8 V18 H7.2 Z M15.2 6 H16.8 V18 H15.2 Z"),
        Line("M7.2 6 H8.8 V18 H7.2 Z M15.2 6 H16.8 V18 H15.2 Z"),
    ]
    Step [
        Fill("M6 6 L14 12 L6 18 Z"),
        Line("M6 6 L14 12 L6 18 Z M19 5.5 V18.5"),
    ]
    FastForward [
        Fill("M4 6.5 L11 12 L4 17.5 Z M13 6.5 L20 12 L13 17.5 Z"),
        Line("M4 6.5 L11 12 L4 17.5 Z M13 6.5 L20 12 L13 17.5 Z"),
    ]
    Reset [
        Line("M4.5 12 A7.5 7.5 0 1 0 7.2 6.2 L4.5 8.8"),
        Line("M4.5 4.2 V8.8 H9.1"),
    ]
    // Navigation.
    Back [Line("M20 12 H4.5 M11 5.5 L4.5 12 L11 18.5")]
    Menu [Line("M4 6.5 H20 M4 12 H20 M4 17.5 H20")]
    Close [Line("M6 6 L18 18 M18 6 L6 18")]
    Check [Line("M4.5 12.8 L9.6 17.8 L19.5 6.8")]
    Home [Line("M3.5 11.5 L12 4 L20.5 11.5 M6 9.8 V19.5 H18 V9.8 M10 19.5 V14 H14 V19.5")]
    Exit [Line("M10 4.5 H5 V19.5 H10 M10 12 H20 M15.5 7.5 L20 12 L15.5 16.5")]
    ArrowLeft [Line("M14.5 5.5 L8 12 L14.5 18.5")]
    ArrowRight [Line("M9.5 5.5 L16 12 L9.5 18.5")]
    ArrowUp [Line("M5.5 14.5 L12 8 L18.5 14.5")]
    ArrowDown [Line("M5.5 9.5 L12 16 L18.5 9.5")]
    // Editing.
    Plus [Line("M12 5 V19 M5 12 H19")]
    Minus [Line("M5 12 H19")]
    Trash [
        Line("M4 6.5 H20 M9 6.2 V4 H15 V6.2 M6 6.8 L7 20 H17 L18 6.8"),
        Thin("M10.2 10.5 V16.3 M13.8 10.5 V16.3"),
    ]
    RotateLeft [
        Line("M6.4 7 A8 8 0 1 1 4 13"),
        Line("M6 2.8 V7.4 H10.6"),
    ]
    RotateRight [
        Line("M17.6 7 A8 8 0 1 0 20 13"),
        Line("M18 2.8 V7.4 H13.4"),
    ]
    FlipHorizontal [
        Line("M9 6 V18 H3.2 Z"),
        Fill("M15 6 V18 H20.8 Z"),
        Line("M15 6 V18 H20.8 Z"),
        Thin("M12 3.5 V5.5 M12 9 V11 M12 14 V16 M12 19 V21"),
    ]
    Resize [Line("M3 12 H21 M7 7.8 L2.8 12 L7 16.2 M17 7.8 L21.2 12 L17 16.2 M12 7.5 V16.5")]
    Move [Line("M12 3 V21 M3 12 H21 M9.3 5.6 L12 2.9 L14.7 5.6 M9.3 18.4 L12 21.1 L14.7 18.4 M5.6 9.3 L2.9 12 L5.6 14.7 M18.4 9.3 L21.1 12 L18.4 14.7")]
    Undo [Line("M8.5 4.5 L4 9 L8.5 13.5 M4.5 9 H14.5 A5 5 0 0 1 14.5 19 H8")]
    Redo [Line("M15.5 4.5 L20 9 L15.5 13.5 M19.5 9 H9.5 A5 5 0 0 0 9.5 19 H16")]
    Edit [
        Line("M4 20 L5 15.6 L16.2 4.4 L19.6 7.8 L8.4 19 Z"),
        Line("M13.6 7 L17 10.4"),
    ]
    Copy [
        Line("M9 8.5 H20 V20 H9 Z"),
        Line("M5.5 15.5 H4 V4 H15 V5"),
    ]
    Duplicate [
        Line("M9 9 H20.5 V20.5 H9 Z"),
        Line("M5.5 15 H3.5 V3.5 H15 V5.5"),
        Thin("M14.75 12 V17.5 M12 14.75 H17.5"),
    ]
    Paste [
        Line("M8.5 5 H5 V20.5 H19 V5 H15.5"),
        Line("M9 3 H15 V7 H9 Z"),
        Thin("M8.5 11.5 H15.5 M8.5 15.5 H13"),
    ]
    Select [Line("M4 8 V4 H8 M16 4 H20 V8 M20 16 V20 H16 M8 20 H4 V16 M11 4 H13 M11 20 H13 M4 11 V13 M20 11 V13")]
    Grid [Line("M4 4 H20 V20 H4 Z M4 9.35 H20 M4 14.65 H20 M9.35 4 V20 M14.65 4 V20")]
    ZoomIn [Line("M10.5 4 A6.5 6.5 0 1 0 10.5 17 A6.5 6.5 0 1 0 10.5 4 M15.4 15.4 L20.5 20.5 M10.5 7.8 V13.2 M7.8 10.5 H13.2")]
    ZoomOut [Line("M10.5 4 A6.5 6.5 0 1 0 10.5 17 A6.5 6.5 0 1 0 10.5 4 M15.4 15.4 L20.5 20.5 M7.8 10.5 H13.2")]
    Search [Line("M10.5 4 A6.5 6.5 0 1 0 10.5 17 A6.5 6.5 0 1 0 10.5 4 M15.4 15.4 L20.5 20.5")]
    Hand [
        Line("M8 13 V6 A1.6 1.6 0 0 1 11.2 6 V11 M11.2 11 V4.6 A1.6 1.6 0 0 1 14.4 4.6 V11 M14.4 11 V6.2 A1.6 1.6 0 0 1 17.6 6.2 V12 M17.6 11.5 V9.4 A1.5 1.5 0 0 1 20.6 9.4 V14.5 A6.5 6.5 0 0 1 14.1 21 H13 A6.5 6.5 0 0 1 7.6 18.2 L3.9 12.7 A1.6 1.6 0 0 1 6.6 11 L8 13"),
    ]
    Snap [
        Line("M5 5 V12 A7 7 0 0 0 19 12 V5 H14.8 V12 A2.8 2.8 0 0 1 9.2 12 V5 Z"),
        Line("M5 9 H9.2 M14.8 9 H19"),
    ]
    More [
        Fill("M5.5 9.9 A2.1 2.1 0 1 0 5.5 14.1 A2.1 2.1 0 1 0 5.5 9.9 M12 9.9 A2.1 2.1 0 1 0 12 14.1 A2.1 2.1 0 1 0 12 9.9 M18.5 9.9 A2.1 2.1 0 1 0 18.5 14.1 A2.1 2.1 0 1 0 18.5 9.9"),
    ]
    Text [Line("M5 7 V4.5 H19 V7 M12 4.5 V19.5 M9 19.5 H15")]
    Shield [
        Line("M12 3 L19.5 6 V11.5 C19.5 16.5 16 19.8 12 21 C8 19.8 4.5 16.5 4.5 11.5 V6 Z"),
        Line("M8.5 11.8 L11 14.4 L15.6 9.2"),
    ]
    // Connections.
    Rope [
        Line("M3.6 17 C5.4 11 9 11 10.8 14 C12.6 17 16.4 17 18.6 10.6"),
        Line("M18.9 5 A2.4 2.4 0 1 0 18.9 9.8 A2.4 2.4 0 1 0 18.9 5"),
    ]
    Belt [
        Line("M7 6.5 H17 A5.5 5.5 0 0 1 17 17.5 H7 A5.5 5.5 0 0 1 7 6.5 Z"),
        Fill("M7 10 A2 2 0 1 0 7 14 A2 2 0 1 0 7 10 M17 10 A2 2 0 1 0 17 14 A2 2 0 1 0 17 10"),
    ]
    Wire [
        Line("M9 3 V7 M15 3 V7 M6 7 H18 V10 A6 6 0 0 1 6 10 Z M12 16 V21"),
        Fill("M6 7 H18 V10 A6 6 0 0 1 6 10 Z"),
    ]
    // Files.
    Save [
        Line("M4 4 H16.2 L20 7.8 V20 H4 Z"),
        Line("M8 4.4 V8.6 H14.6 V4.4 M7.6 19.6 V13.4 H16.4 V19.6"),
    ]
    OpenFolder [Line("M3.5 18.5 V5.5 H9.4 L11.6 8 H18.5 V10.8 M3.5 18.5 L6.6 10.8 H21.2 L18.2 18.5 Z")]
    Share [
        Line("M7 12 L17 6.4 M7 12 L17 17.6"),
        Fill("M6.5 9 A3 3 0 1 0 6.5 15 A3 3 0 1 0 6.5 9 M17.4 3 A3 3 0 1 0 17.4 9 A3 3 0 1 0 17.4 3 M17.4 15 A3 3 0 1 0 17.4 21 A3 3 0 1 0 17.4 15"),
    ]
    Download [Line("M12 3.5 V15 M7 10.3 L12 15.3 L17 10.3 M4 16 V20 H20 V16")]
    Upload [Line("M12 15.5 V4 M7 8.7 L12 3.7 L17 8.7 M4 16 V20 H20 V16")]
    // System.
    Settings [
        Fill("M10.4 2 H13.6 L14.2 4.7 A7.6 7.6 0 0 1 16.3 5.6 L18.7 4.1 L20.9 6.3 L19.4 8.7 A7.6 7.6 0 0 1 20.3 10.8 L23 11.4 V12.6 L20.3 13.2 A7.6 7.6 0 0 1 19.4 15.3 L20.9 17.7 L18.7 19.9 L16.3 18.4 A7.6 7.6 0 0 1 14.2 19.3 L13.6 22 H10.4 L9.8 19.3 A7.6 7.6 0 0 1 7.7 18.4 L5.3 19.9 L3.1 17.7 L4.6 15.3 A7.6 7.6 0 0 1 3.7 13.2 L1 12.6 V11.4 L3.7 10.8 A7.6 7.6 0 0 1 4.6 8.7 L3.1 6.3 L5.3 4.1 L7.7 5.6 A7.6 7.6 0 0 1 9.8 4.7 Z"),
        Cut("M12 8.2 A3.8 3.8 0 1 0 12 15.8 A3.8 3.8 0 1 0 12 8.2 Z"),
    ]
    Volume [
        Fill("M3.5 9.5 H7 L12 5 V19 L7 14.5 H3.5 Z"),
        Line("M3.5 9.5 H7 L12 5 V19 L7 14.5 H3.5 Z"),
        Line("M15.6 9 A4.3 4.3 0 0 1 15.6 15 M18.3 6.2 A8.2 8.2 0 0 1 18.3 17.8"),
    ]
    VolumeOff [
        Fill("M3.5 9.5 H7 L12 5 V19 L7 14.5 H3.5 Z"),
        Line("M3.5 9.5 H7 L12 5 V19 L7 14.5 H3.5 Z"),
        Line("M16 9.5 L21 14.5 M21 9.5 L16 14.5"),
    ]
    Music [
        Line("M9 17.5 V5.6 L19.5 3.6 V15.5"),
        Fill("M9 5.6 L19.5 3.6 V7.6 L9 9.6 Z"),
        Fill("M6.4 14.6 A3.1 2.9 0 1 0 6.4 20.4 A3.1 2.9 0 1 0 6.4 14.6 M16.9 12.6 A3.1 2.9 0 1 0 16.9 18.4 A3.1 2.9 0 1 0 16.9 12.6"),
        Line("M9 17.5 A2.6 2.6 0 0 1 6.4 19.4"),
    ]
    Fullscreen [Line("M4 9 V4 H9 M15 4 H20 V9 M20 15 V20 H15 M9 20 H4 V15")]
    Keyboard [
        Line("M2.8 6 H21.2 V18 H2.8 Z"),
        Line("M6.8 10 V10.01 M10.3 10 V10.01 M13.7 10 V10.01 M17.2 10 V10.01 M8.5 14.2 H15.5"),
    ]
    List [Line("M9 6 H20 M9 12 H20 M9 18 H20 M4.4 6 V6.01 M4.4 12 V12.01 M4.4 18 V18.01")]
    User [
        Line("M12 4 A4 4 0 1 0 12 12 A4 4 0 1 0 12 4"),
        Line("M4.5 20.5 C4.5 13.6 19.5 13.6 19.5 20.5"),
    ]
    Clock [Line("M12 3.5 A8.5 8.5 0 1 0 12 20.5 A8.5 8.5 0 1 0 12 3.5 M12 7.5 V12 L15.2 14")]
    Wrench [Line("M20 7.4 A5 5 0 0 1 13.3 12.6 L7.4 18.9 A2.1 2.1 0 0 1 4.6 16.1 L11 10.2 A5 5 0 0 1 16.4 3.8 L13.6 6.9 L14 9.7 L16.9 10.2 Z")]
    Layers [Line("M12 3.5 L21 8.3 L12 13.1 L3 8.3 Z M3.6 12.3 L12 16.8 L20.4 12.3 M3.6 16.2 L12 20.7 L20.4 16.2")]
    // Progress and hints.
    Star [
        Fill("M12 3 L14.8 8.8 L21.1 9.6 L16.5 14 L17.7 20.3 L12 17.2 L6.3 20.3 L7.5 14 L2.9 9.6 L9.2 8.8 Z"),
        Thin("M12 3 L14.8 8.8 L21.1 9.6 L16.5 14 L17.7 20.3 L12 17.2 L6.3 20.3 L7.5 14 L2.9 9.6 L9.2 8.8 Z"),
    ]
    StarOutline [Thin("M12 3 L14.8 8.8 L21.1 9.6 L16.5 14 L17.7 20.3 L12 17.2 L6.3 20.3 L7.5 14 L2.9 9.6 L9.2 8.8 Z")]
    // The three stars of a level, which say what they are for.
    StarSolved [
        Fill("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Line("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        CutLine("M8.3 12.8 L11 15.4 L15.7 10"),
    ]
    StarSolvedOutline [
        Thin("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Line("M8.3 12.8 L11 15.4 L15.7 10"),
    ]
    StarFrugal [
        Fill("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Line("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        CutLine("M15.5 12.6 L13.8 15.6 L10.2 15.6 L8.5 12.6 L10.2 9.6 L13.8 9.6 Z"),
    ]
    StarFrugalOutline [
        Thin("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Line("M15.5 12.6 L13.8 15.6 L10.2 15.6 L8.5 12.6 L10.2 9.6 L13.8 9.6 Z"),
    ]
    StarUnaided [
        Fill("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Line("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Cut("M12 8 A3.4 3.4 0 0 1 13.7 14.3 V15.2 H10.3 V14.3 A3.4 3.4 0 0 1 12 8 Z"),
        CutLine("M10.6 17.1 H13.4"),
    ]
    StarUnaidedOutline [
        Thin("M12.0 2.5 L15.7 7.6 L21.7 9.5 L18.0 14.6 L18.0 21.0 L12.0 19.0 L6.0 21.0 L6.0 14.6 L2.3 9.5 L8.3 7.6 Z"),
        Fill("M12 8 A3.4 3.4 0 0 1 13.7 14.3 V15.2 H10.3 V14.3 A3.4 3.4 0 0 1 12 8 Z"),
        Thin("M10.6 17.1 H13.4"),
    ]
    Lock [
        Line("M8 11 V8 A4 4 0 0 1 16 8 V11"),
        Fill("M6 11 H18 V19.5 H6 Z"),
        Line("M6 11 H18 V19.5 H6 Z"),
        CutLine("M12 14.2 V16.4"),
    ]
    Unlock [
        Line("M8 11 V7.5 A4 4 0 0 1 15.7 6"),
        Fill("M6 11 H18 V19.5 H6 Z"),
        Line("M6 11 H18 V19.5 H6 Z"),
        CutLine("M12 14.2 V16.4"),
    ]
    Trophy [
        Fill("M7 4 H17 V9.5 A5 5 0 0 1 7 9.5 Z"),
        Line("M7 4 H17 V9.5 A5 5 0 0 1 7 9.5 Z"),
        Line("M6.8 5.8 H3.4 C3.4 9.4 4.8 11 7.4 11.2 M17.2 5.8 H20.6 C20.6 9.4 19.2 11 16.6 11.2 M12 14.8 V18.6 M8 20 H16"),
    ]
    Flag [
        Line("M5.5 3.5 V21"),
        Fill("M5.5 4.5 C9 2.8 12 6.4 19 4.6 V13.6 C12 15.4 9 11.8 5.5 13.5 Z"),
        Line("M5.5 4.5 C9 2.8 12 6.4 19 4.6 V13.6 C12 15.4 9 11.8 5.5 13.5 Z"),
    ]
    Target [
        Line("M12 3.5 A8.5 8.5 0 1 0 12 20.5 A8.5 8.5 0 1 0 12 3.5 M12 7.8 A4.2 4.2 0 1 0 12 16.2 A4.2 4.2 0 1 0 12 7.8"),
        Fill("M12 10.4 A1.6 1.6 0 1 0 12 13.6 A1.6 1.6 0 1 0 12 10.4"),
    ]
    Hint [
        Line("M9 16.2 C9 13.4 5.8 12.6 5.8 8.9 A6.2 6.2 0 0 1 18.2 8.9 C18.2 12.6 15 13.4 15 16.2 Z"),
        Line("M9.6 19 H14.4 M10.9 21.6 H13.1"),
    ]
    Info [
        Line("M12 3.2 A8.8 8.8 0 1 0 12 20.8 A8.8 8.8 0 1 0 12 3.2"),
        Line("M12 11.4 V16.4 M12 7.7 V7.71"),
    ]
    Question [
        Line("M12 3.2 A8.8 8.8 0 1 0 12 20.8 A8.8 8.8 0 1 0 12 3.2"),
        Line("M9.4 9.6 A2.7 2.7 0 1 1 13.4 11.9 C12.4 12.5 12 12.9 12 13.8 M12 16.8 V16.81"),
    ]
    Warning [
        Line("M12 4 L21 19.8 H3 Z"),
        Line("M12 10 V14 M12 16.8 V16.81"),
    ]
    Eye [
        Line("M2.5 12 C6.5 4.4 17.5 4.4 21.5 12 C17.5 19.6 6.5 19.6 2.5 12 Z"),
        Fill("M12 8.8 A3.2 3.2 0 1 0 12 15.2 A3.2 3.2 0 1 0 12 8.8"),
    ]
    EyeOff [
        Line("M2.5 12 C6.5 4.4 17.5 4.4 21.5 12 C17.5 19.6 6.5 19.6 2.5 12 Z"),
        Fill("M12 8.8 A3.2 3.2 0 1 0 12 15.2 A3.2 3.2 0 1 0 12 8.8"),
        CutLine("M6 3.4 L21 18.4"),
        Line("M4 4 L20 20"),
    ]
    // Kinds of parts.
    Ball [
        Line("M12 3.5 A8.5 8.5 0 1 0 12 20.5 A8.5 8.5 0 1 0 12 3.5"),
        Thin("M12 3.5 V20.5 M3.5 12 H20.5 M6 6 C9.6 9.6 9.6 14.4 6 18 M18 6 C14.4 9.6 14.4 14.4 18 18"),
    ]
    Bolt [
        Fill("M13.6 3 L5.4 13.4 H11.2 L10.2 21 L18.6 10.4 H12.6 Z"),
        Line("M13.6 3 L5.4 13.4 H11.2 L10.2 21 L18.6 10.4 H12.6 Z"),
    ]
    Flame [Line("M12.4 3 C13 7.4 18.2 9 18.2 14.4 A6.2 6.2 0 0 1 5.8 14.4 C5.8 11.6 7.4 10 8.4 8.2 C9 9.8 9.8 10.6 10.8 11 C10.6 8 11 5 12.4 3 Z")]
}

impl Icon {
    /// Coverage of the icon at `size` x `size` pixels.
    pub(crate) fn rasterize(self, size: u32) -> (Placement, Vec<u8>) {
        let mut target = vec![0u8; (size * size) as usize];
        let mut layer = target.clone();
        let scale = size as f32 / GRID;
        // Hairlines vanish at small sizes, so widths never go below a pixel.
        let width = |w: f32| (w * scale).max(1.2);
        for shape in self.shapes() {
            let (path, stroke, cut) = match shape {
                Line(path) => (path, Some(width(LINE_WIDTH)), false),
                Thin(path) => (path, Some(width(THIN_WIDTH)), false),
                Fill(path) => (path, None, false),
                Cut(path) => (path, None, true),
                CutLine(path) => (path, Some(width(LINE_WIDTH)), true),
            };
            let transform = Transform::scale(scale, scale);
            let commands: Vec<Command> = path.commands().map(|c| c.transform(&transform)).collect();
            let mut outline;
            let style = match stroke {
                Some(width) => {
                    outline = Stroke::new(width);
                    outline.join(Join::Round).cap(Cap::Round);
                    Style::Stroke(outline)
                }
                None => Style::default(),
            };
            layer.fill(0);
            Mask::new(&commands)
                .style(style)
                .size(size, size)
                .render_into(&mut layer, None);
            for (dst, &src) in target.iter_mut().zip(&layer) {
                *dst = if cut {
                    (u32::from(*dst) * u32::from(255 - src) / 255) as u8
                } else {
                    // Screen blend, so that touching edges join without a seam.
                    let gap = u32::from(255 - *dst) * u32::from(255 - src) / 255;
                    255 - gap as u8
                };
            }
        }
        (
            Placement {
                left: 0,
                top: 0,
                width: size,
                height: size,
            },
            target,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_draw_inside_their_box() {
        assert!(Icon::ALL.len() >= 50);
        for &icon in Icon::ALL {
            for size in [1, 16, 48] {
                let (place, data) = icon.rasterize(size);
                assert_eq!(
                    (place.width, place.height, data.len()),
                    (size, size, (size * size) as usize)
                );
            }
            let (_, data) = icon.rasterize(48);
            let ink: u32 = data.iter().map(|&v| u32::from(v)).sum::<u32>() / 255;
            assert!(ink > 80, "{} is nearly empty: {ink}", icon.name());
            // A cropped shape shows as solid coverage along the border.
            let clipped = (0..48).any(|i| {
                [i, 47 * 48 + i, i * 48, i * 48 + 47]
                    .iter()
                    .any(|&p| data[p] > 200)
            });
            assert!(!clipped, "{} touches the edge of its box", icon.name());
        }
    }
}
