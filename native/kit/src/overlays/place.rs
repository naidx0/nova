//! Where a popover goes: next to its trigger on the preferred side, flipped to the opposite side
//! when that side has no room and the other has more, then shifted along the side so it stays a
//! margin inside the layer. Pure geometry in one unit (the layer's pixels), so it is tested alone.

/// A rectangle: origin and size.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// The trigger side the popover opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    pub fn opposite(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
    fn vertical(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
}

/// How the popover lines up with the trigger along the side: start edges, centres or end edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// Placement preferences. `gap` is the space between trigger and popover; `shift` moves the
/// popover along the side (positive = right or down) before collision handling; `margin` is the
/// least distance kept from the layer's edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub side: Side,
    pub align: Align,
    pub gap: f32,
    pub shift: f32,
    pub margin: f32,
}

impl Placement {
    /// A menu under its trigger, right edges together, 4 below: every select and header menu in
    /// settings, so a menu wider than its button never hangs past the button's card (515).
    pub const MENU: Self = Self::new(Side::Bottom, Align::End).gap(4.0);

    pub const fn new(side: Side, align: Align) -> Self {
        Self { side, align, gap: 6.0, shift: 0.0, margin: 8.0 }
    }
    pub const fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }
    pub const fn shift(mut self, shift: f32) -> Self {
        self.shift = shift;
        self
    }
    pub const fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }
}

/// Places a `w` x `h` popover next to `anchor` inside `layer`. Returns the rectangle and the side
/// it ended up on.
pub fn place(anchor: Rect, w: f32, h: f32, layer: Rect, p: Placement) -> (Rect, Side) {
    place_in(anchor, w, h, layer, p, false)
}

/// [`place`] for a holder that scrolls what it holds (the overlay layer, the Pilot panel's lists): a popover
/// taller than the room on its side keeps to that side and is cut to the room, never pushed back over its trigger
/// (687).
pub fn place_cut(anchor: Rect, w: f32, h: f32, layer: Rect, p: Placement) -> (Rect, Side) {
    place_in(anchor, w, h, layer, p, true)
}

fn place_in(anchor: Rect, w: f32, h: f32, layer: Rect, p: Placement, cut: bool) -> (Rect, Side) {
    let room = |side: Side| match side {
        Side::Top => anchor.y - layer.y - p.gap - p.margin,
        Side::Bottom => layer.bottom() - anchor.bottom() - p.gap - p.margin,
        Side::Left => anchor.x - layer.x - p.gap - p.margin,
        Side::Right => layer.right() - anchor.right() - p.gap - p.margin,
    };
    let need = if p.side.vertical() { h } else { w };
    let side = if room(p.side) < need && room(p.side.opposite()) > room(p.side) { p.side.opposite() } else { p.side };
    let h = if cut && side.vertical() && room(side) > 0.0 { h.min(room(side)) } else { h };
    // Never taller than the window (UI-RULES 5): a side-placed popover scrolls inside itself too.
    let h = if cut { h.min((layer.h - 2.0 * p.margin).max(0.0)) } else { h };

    let along = |start: f32, len: f32, size: f32| match p.align {
        Align::Start => start,
        Align::Center => start + (len - size) / 2.0,
        Align::End => start + len - size,
    } + p.shift;
    let (mut x, mut y) = match side {
        Side::Top => (along(anchor.x, anchor.w, w), anchor.y - p.gap - h),
        Side::Bottom => (along(anchor.x, anchor.w, w), anchor.bottom() + p.gap),
        Side::Left => (anchor.x - p.gap - w, along(anchor.y, anchor.h, h)),
        Side::Right => (anchor.right() + p.gap, along(anchor.y, anchor.h, h)),
    };
    // Keep it inside the layer: shift along both axes (on the side axis this only matters when
    // neither side had room), the start edge winning when the popover is larger than the layer.
    x = clamp_into(x, w, layer.x + p.margin, layer.right() - p.margin);
    y = clamp_into(y, h, layer.y + p.margin, layer.bottom() - p.margin);
    (Rect::new(x, y, w, h), side)
}

fn clamp_into(v: f32, size: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi - size).max(lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: Rect = Rect::new(0.0, 0.0, 1404.0, 864.0);

    /// UI-RULES 5: a popover is never taller than the window, on any side; the layer scrolls the rest inside it.
    #[test]
    fn a_popover_height_is_capped_at_the_window() {
        let trigger = Rect::new(300.0, 400.0, 120.0, 28.0);
        for side in [Side::Bottom, Side::Top, Side::Right, Side::Left] {
            let p = Placement::new(side, Align::Start);
            let (r, _) = place_cut(trigger, 240.0, 2000.0, LAYER, p);
            assert!(r.h <= LAYER.h - 2.0 * p.margin, "{side:?}: {r:?} is taller than the window");
            assert!(r.y >= LAYER.y + p.margin && r.bottom() <= LAYER.bottom() - p.margin, "{side:?}: {r:?} runs off the window");
        }
        let (r, _) = place_cut(trigger, 240.0, 300.0, LAYER, Placement::new(Side::Right, Align::Start));
        assert_eq!(r.h, 300.0, "a popover that fits keeps its height");
    }

    #[test]
    fn opens_on_the_preferred_side_with_the_gap() {
        // 009: the workspace switcher opens under its header, left edges together.
        let trigger = Rect::new(18.0, 58.0, 150.0, 26.0);
        let (r, side) = place(trigger, 290.0, 311.0, LAYER, Placement::new(Side::Bottom, Align::Start).gap(0.0).shift(-2.0));
        assert_eq!(side, Side::Bottom);
        assert_eq!((r.x, r.y), (16.0, 84.0));
    }

    #[test]
    fn flips_when_the_preferred_side_has_no_room() {
        // A menu asked to open below a trigger near the bottom goes above it instead.
        let trigger = Rect::new(485.0, 826.0, 28.0, 28.0);
        let (r, side) = place(trigger, 250.0, 244.0, LAYER, Placement::new(Side::Bottom, Align::Start));
        assert_eq!(side, Side::Top);
        assert_eq!(r.bottom(), 826.0 - 6.0);
    }

    #[test]
    fn stays_put_when_neither_side_is_better() {
        // Negative control: both sides too small, the preferred side has more room, no flip.
        let trigger = Rect::new(100.0, 500.0, 20.0, 20.0);
        let layer = Rect::new(0.0, 0.0, 400.0, 700.0);
        let (_, side) = place(trigger, 100.0, 600.0, layer, Placement::new(Side::Top, Align::Start));
        assert_eq!(side, Side::Top);
    }

    #[test]
    fn shifts_back_inside_the_layer_along_the_side() {
        // 008: the notifications panel under a trigger at the right edge ends a margin inside.
        let trigger = Rect::new(1380.0, 10.0, 20.0, 30.0);
        let (r, _) = place(trigger, 360.0, 260.0, LAYER, Placement::new(Side::Bottom, Align::Start).margin(16.0));
        assert_eq!(r.right(), 1404.0 - 16.0);
        let (r, _) = place(Rect::new(2.0, 10.0, 20.0, 30.0), 360.0, 260.0, LAYER, Placement::new(Side::Bottom, Align::End).margin(16.0));
        assert_eq!(r.x, 16.0);
    }

    #[test]
    fn a_popover_taller_than_the_room_below_is_cut_to_it_and_keeps_off_its_trigger() {
        // 687: the Pilot settings panel (700 tall) under a header button in a 480 tall window: it starts 4 under
        // the button and ends a margin above the window's bottom, never shifted up over the button.
        let trigger = Rect::new(600.0, 12.0, 80.0, 28.0);
        let layer = Rect::new(0.0, 0.0, 720.0, 480.0);
        let (r, side) = place_cut(trigger, 360.0, 700.0, layer, Placement::MENU);
        assert_eq!(side, Side::Bottom);
        assert_eq!((r.y, r.bottom(), r.right()), (44.0, 472.0, 680.0));
        // Control: one that fits keeps its height.
        let (r, _) = place_cut(trigger, 360.0, 300.0, layer, Placement::MENU);
        assert_eq!((r.y, r.h), (44.0, 300.0));
    }

    #[test]
    fn a_popover_taller_than_both_sides_stays_whole_and_shifts_inside_the_layer() {
        // The thread preview and link cards draw at the rect's x and y at full height: a card taller than the room
        // on either side keeps its height and moves up inside the layer, never runs past its bottom (687 review).
        let trigger = Rect::new(100.0, 200.0, 20.0, 20.0);
        let layer = Rect::new(0.0, 0.0, 720.0, 480.0);
        let (r, side) = place(trigger, 300.0, 300.0, layer, Placement::new(Side::Bottom, Align::Start));
        assert_eq!(side, Side::Bottom);
        assert_eq!((r.y, r.h, r.bottom()), (172.0, 300.0, 472.0));
        // A holder that scrolls opts into the cut: the same card keeps under its trigger, cut to the room.
        let (r, _) = place_cut(trigger, 300.0, 300.0, layer, Placement::new(Side::Bottom, Align::Start));
        assert_eq!((r.y, r.h), (226.0, 246.0));
    }

    #[test]
    fn aligns_centre_and_end() {
        let trigger = Rect::new(600.0, 300.0, 100.0, 20.0);
        let (c, _) = place(trigger, 40.0, 20.0, LAYER, Placement::new(Side::Bottom, Align::Center));
        assert_eq!(c.x, 630.0);
        let (e, _) = place(trigger, 40.0, 20.0, LAYER, Placement::new(Side::Right, Align::End));
        assert_eq!((e.x, e.y), (706.0, 300.0));
    }

    #[test]
    fn right_side_flips_to_left_at_the_window_edge() {
        // 013: the model selector beside the menu flips left when the menu sits at the right edge.
        let menu = Rect::new(1150.0, 600.0, 240.0, 172.0);
        let (r, side) = place(menu, 440.0, 244.0, LAYER, Placement::new(Side::Right, Align::End));
        assert_eq!(side, Side::Left);
        assert_eq!(r.right(), 1150.0 - 6.0);
        assert_eq!(r.bottom(), 772.0);
    }
}
