//! The tabs and the window's own buttons.

use nova_model::Status;
use stencil_ui::{Document, Flip, NodeId, ui};

use super::{Do, EASE, icons::Icon};
use crate::state::{Input, Show, State};

pub fn draw(doc: &mut Document, root: NodeId, state: &State) {
    let desk = state.desk();
    let many = desk.tabs.len() > 1;
    let (mut light, mut lit) = (NodeId::default(), NodeId::default());
    let mut other = NodeId::default();
    ui!(retain doc, root =>
        <header class="top">
            <button class="ic" title="Hide or show sessions" aria-label="Hide or show sessions"
                aria-expanded={(!state.slim).to_string()} on:click={Input::Slim}><i:left/></button>
            <div class="tabs" role="tablist">
                <b ref={&mut light} class="hl"></b>
                for (i, tab) in desk.tabs.iter().enumerate(), key = tab[0].key {
                    <div ref={if i == desk.cur { &mut lit } else { &mut other }} class="tab" class:on={i == desk.cur}
                        class:many={many}>
                        <button class="t" role="tab" aria-selected={(i == desk.cur).to_string()} on:click={Input::Tab(i)}>
                            <span class:sh={i != desk.cur && works(state, &tab[0].show)}>{state.name(&tab[0].show)}</span>
                        </button>
                        if many {
                            <button class="x" title="Close" aria-label={format!("Close {}", state.name(&tab[0].show))}
                                on:click={Input::Shut(i)}><i:x/></button>
                        }
                    </div>
                }
            </div>
            <button class="ic" title="New tab" aria-label="New tab" on:click={Input::NewTab(None)}><i:plus/></button>
            <div class="gap"></div>
            <button class="ic" class:on={state.panes().len() > 1} title="Open something beside"
                aria-label="Open something beside" on:click={Input::Beside}><i:beside/></button>
            <div class="wc">
                <button class="ic" title="Minimize" aria-label="Minimize" on:click={Do::Minimize}><i:minimize/></button>
                <button id="maximize" class="ic" title="Maximize" aria-label="Maximize"
                    on:click={Do::Maximize}><i:maximize/></button>
                <button class="ic" title="Close" aria-label="Close window" on:click={Do::Close}><i:x/></button>
            </div>
        </header>
    );
    doc.glide_to(light, Some(lit), Flip::eased(240.0, EASE));
}

fn works(state: &State, show: &Show) -> bool {
    show.chat().and_then(|id| state.session(id)).is_some_and(|s| s.status == Status::Working)
}
