//! A local command is started only by Add, never just by showing the list.
use super::change;
use crate::{
    nova::Nova,
    press::{ends, press, typing},
};
use nova_desk::{AcpState, Desk};
use nova_model::{AcpCommand, AskAcp};
use stencil_ui::{Document, Event, NodeId, input::FieldIdentity, ui};

pub(super) fn toggle(nova: &mut Nova) {
    let open = change(nova, |page, d| {
        if d.acp.busy() {
            return false;
        }
        let opens = page.acp.is_none();
        page.connected.every = opens;
        page.open = None;
        page.acp = opens.then(AcpCommand::default);
        if opens {
            d.ask_acp(AskAcp::List);
        } else {
            d.close_acp();
        }
        opens
    });
    nova.focus_on(if open { "acp-command" } else { "add-agent" }, None);
}

pub(super) fn remove(nova: &mut Nova, name: &str) {
    change(nova, |page, d| {
        page.open = None;
        d.ask_acp(AskAcp::Remove(name.into()));
    });
}

fn add(nova: &mut Nova) {
    change(nova, |page, d| {
        if let Some(draft) = &page.acp
            && !draft.command.trim().is_empty()
        {
            d.ask_acp(AskAcp::Add(draft.clone()));
        }
    });
}

fn typed(nova: &mut Nova, label: bool, text: String) {
    change(nova, |page, d| {
        if let Some(draft) = &mut page.acp
            && !d.acp.busy()
        {
            if label {
                draft.label = text;
            } else {
                draft.command = text;
            }
            if matches!(d.acp, AcpState::Failed(_)) {
                d.acp = AcpState::Choosing;
            }
        }
    });
}

fn finish(nova: &mut Nova, text: Option<String>) {
    if text.is_some() {
        add(nova);
    } else {
        toggle(nova);
    }
}

pub(super) fn draw(doc: &mut Document, at: NodeId, d: &Desk, draft: &AcpCommand) -> NodeId {
    let busy = d.acp.busy();
    let (mut command, mut name) = (NodeId::default(), NodeId::default());
    let node = ui!(retain doc, at =>
        <div class="plug-looked" role="group" aria-label="Add an ACP agent">
            <b>"Add an ACP agent"</b>
            if draft.command.is_empty() {
                for (i, offer) in d.acp_choices.iter().enumerate(), key = offer.command.clone() {
                    <div class="connected-line">
                        <span title={&offer.command}>{&offer.command}</span>
                        <button id={format!("acp-choice-{i}")} class="act bare" disabled={busy} on:click={press({
                            let it = offer.clone();
                            move |n| {
                                change(n, |p, _| p.acp = Some(it.clone()));
                                n.focus_on("acp-command", None);
                            }
                        })}>{&offer.label}</button>
                    </div>
                }
            }
            <input ref={&mut command} id="acp-command" class="types centre-entry" autocomplete="off"
                placeholder="Command, such as my-agent --acp" aria-label="Agent command" disabled={busy}
                on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| typed(n, false, text))}
                on:keydown={|doc: &mut Document, ev: &mut Event| ends(doc, ev, finish)}/>
            <input ref={&mut name} id="acp-name" class="types centre-entry" autocomplete="off"
                placeholder="Name (optional)" aria-label="Agent name" disabled={busy}
                on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| typed(n, true, text))}
                on:keydown={|doc: &mut Document, ev: &mut Event| ends(doc, ev, finish)}/>
            if let AcpState::Failed(why) = &d.acp {
                <p id="acp-status" class="plug-says wrong" role="status">{why}</p>
            } else if busy {
                <p role="status">"Checking the command"</p>
            } else {
                <p>"Add starts this program. Leave out keys and passwords."</p>
            }
            <div class="plug-acts">
                <button class="act main" id="acp-add" disabled={busy || draft.command.trim().is_empty()}
                    on:click={press(add)}>"Add"</button>
                <button class="act bare" id="acp-cancel" disabled={busy} on:click={press(toggle)}>"Cancel"</button>
            </div>
        </div>
    );
    doc.sync_input_value(command, FieldIdentity::Stable, &draft.command);
    doc.sync_input_value(name, FieldIdentity::Stable, &draft.label);
    node
}

#[cfg(test)]
mod tests;
