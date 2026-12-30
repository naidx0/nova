//! How full a limit is, and a thin mark where it would stand if it was used evenly. Every bar of a limit is this one.

use nova_desk::Limit;

use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

pub const SHEET: Sheet = sheet!("pace.css");

/// `track`: the class of the bar itself. `stops`: the keyboard comes to it. In a card that only shows itself it cannot.
pub fn bar(doc: &mut Document, at: NodeId, it: &Limit, track: &'static str, stops: bool) -> NodeId {
    let says = it.even.as_ref().map_or_else(|| format!("{}% used", it.percent), |it| it.says.clone());
    // It stays inside at both ends.
    let mark = it.even.as_ref().map(|it| f32::from(it.part) / 10_000.0);
    let mark = mark.map(|it| format!("left: {:.2}%; margin-left: {:.2}px", it * 100.0, it * -2.0));
    ui!(retain doc, at =>
        <div class="pace" role="meter" tabindex={(stops && mark.is_some()).then_some("0")} title={stops.then(|| says.clone())} aria-label={it.name.clone()}
            aria-valuemin="0" aria-valuemax="100" aria-valuenow={it.percent.to_string()} aria-valuetext={says.clone()}>
            <div class={track}><div style={format!("width: {}%", it.percent)}></div></div>
            if let Some(mark) = &mark { <i class="pace-mark" style={mark.clone()}></i> }
        </div>
    )
}
