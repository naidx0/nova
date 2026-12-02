//! Controls from COMPONENTS.md section E (and the shared surfaces of D and F).
//!
//! Every clickable control shows the pointing hand, fades its hover over 150 ms ease-out and
//! centres its label and icon with `center::centered` (flex centring, see that module).

pub mod attachment;
mod button;
pub mod card;
pub mod dialog;
mod choice;
pub mod composer;
mod edge;
mod empty;
mod field;
mod grip;
mod ring;
mod search;
pub mod focus;
mod hover;
pub mod item;
pub mod menu;
pub mod pick_list;
pub mod rule;
mod rows;
pub mod segmented;
mod slider;
mod spinner;
mod status;
mod surface;
mod tags;
pub mod text_area;
pub mod text_sink;
mod text_field;
mod toggle;
pub mod yes_no;

pub use attachment::{attachment, Attachment};
pub use button::{Button, ButtonKind, ButtonRole, FocusRingShape, Hierarchy, PillSize, Shot, INK_PRIMARY, LONG_MIN, OUTLINE_W, QUIET_HIT_H, SEND_CIRCLE};
pub use choice::{choice_pill, CHOICE_GAP, CHOICE_H, CHOICE_MARK};
pub use edge::{resize_edge, EDGE_HIT, EDGE_LINE, EDGE_TIP};
pub use empty::empty_state;
pub use grip::{grip, show_all_grips, GRIP};
pub use field::{field_well, select, select_edge, select_hover, text_input};
pub use search::{search_field, search_input, search_matches, search_query, search_stage};
pub use composer::{Composer, ComposerConfig, ComposerEvent};
pub use hover::{fade_listener, highlight_mix, hover_mix, hover_state, mix, on_press, press_state, pressed, row_fade_listener, slot_out, turn_mix};
pub use item::{glyph_lead, logo_lead, End, ItemRow, Lead, ITEM_H, ITEM_TEXT_X, LEAD, LEAD_ICON};
pub use menu::{menu_divider, menu_label, menu_row, MenuRow};
pub use rule::{rule_h, rule_v};
pub use ring::ring;
pub use rows::{settings_row, ListRow};
pub use segmented::{corners as segmented_corners, Segmented, TAB_LINE, TAB_PAD};
// The underline tab pieces stay reachable for the callers that still build that row; each use warns.
#[allow(deprecated)]
pub use segmented::{tab_underline, tab_widths, underline_tabs};
pub use slider::Slider;
pub use spinner::{spinner, state_icon, WORKING};
pub use spinner::{bar as loading_bar, ring as loading_ring};
pub use status::{NoticeRow, StatusMark, StatusState, NOTICE_GLYPH, STATUS_DOT, STATUS_GLYPH};
pub use surface::{card, card_mark, edge_wash, fill_corners, washed, washed_fill, mark, MARK_H, card_head_ink, card_header, card_header_at, card_header_role, popover, tooltip, CARD_HEAD_ICON};
pub use tags::{avatar, chip, face_stack, stack_face, Avatar, AvatarFace, dot, STACK_MAX, signal_dot, file_badge, kbd, pill_dot, pill_tag, shimmer_swept, shimmer_text, Chip, PILL_DOT, PILL_DOT_H, SIGNAL_DOT};
pub use text_area::{AreaStyle, TextArea, TextAreaEvent};
pub use text_field::{bind_text_field_keys, input_edge, pill_host, pill_host_h, secure_input, TextField};
pub use toggle::{track_colour, Toggle};
pub use yes_no::YesNo;

use std::rc::Rc;

use gpui::{App, ClickEvent, Window};

/// A click handler shared by controls.
pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// A callback with nothing to pass: a press, a save, an open.
pub type Callback = Rc<dyn Fn(&mut Window, &mut App)>;
/// A row's check changed: the row's index and whether it is now on.
pub type OnCheck = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;
