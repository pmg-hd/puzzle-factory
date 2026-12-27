//! Immediate-mode user interface toolkit.
//!
//! Produces a [`pf_scene::UiFrame`] without touching a window or the GPU. All
//! layout happens in *logical* pixels; [`Input::scale`] maps them to physical
//! ones, and [`ui_scale`] picks a good value for a screen.
//!
//! ```no_run
//! # fn main() -> anyhow::Result<()> {
//! use pf_ui::{Anchor, Button, Fonts, Icon, Input, Ui};
//!
//! let assets = pf_scene::assets::DirAssets::new("assets");
//! let mut ui = Ui::new(Fonts::load(&assets)?);
//! loop {
//!     let input = Input::default(); // filled from window events
//!     ui.begin(&input);
//!     let place = ui.safe().inset(24.0).place(Anchor::Bottom, glam::vec2(220.0, 52.0));
//!     if Button::primary("Play").icon(Icon::Play).show(&mut ui, place).clicked {
//!         // start the machine
//!     }
//!     let frame = ui.end(); // hand over to the renderer
//! #   let _ = frame;
//! #   break;
//! }
//! # Ok(())
//! # }
//! ```

mod atlas;
mod edit;
mod font;
mod geom;
mod icons;
mod id;
mod input;
mod motion;
mod paint;
mod theme;
mod ui;
mod widgets;

pub use edit::TextEdit;
pub use font::{Align, Font, Fonts, Line, TextLayout, TextStyle, VAlign};
pub use geom::{Anchor, Axis, Grid, Insets, Rect, Stack, rect};
pub use icons::Icon;
pub use id::Id;
pub use input::{Input, Key, KeyEvent, ui_scale};
pub use motion::{Motion, Spring, ease_in_out, ease_out, ease_out_back, segment};
pub use paint::Painter;
pub use theme::Theme;
pub use ui::{ClipboardRequest, DragOut, MIN_TOUCH, Response, Sense, SoundCue, Ui, Words};
pub use widgets::button::{Button, ButtonKind, IconButton};
pub use widgets::card::PartCard;
pub use widgets::display::{KeyHint, ProgressBar, Spinner, StarRating};
pub use widgets::modal::{Modal, ModalResponse};
pub use widgets::scroll::ScrollArea;
pub use widgets::tabs::{TabNote, Tabs};
pub use widgets::text_input::{TextArea, TextField, TextInputRequest, TextResponse};
pub use widgets::toast::ToastKind;
pub use widgets::value::{Slider, Stepper, Toggle};

#[cfg(test)]
mod test_util;
