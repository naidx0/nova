//! Named engine operations. Keep this allowlist explicit, including which arguments cross IPC.
use seq_shell::{rt::block_on, Api, R};
use serde_json::{json, Value};
use std::sync::Arc;

fn get<T: serde::de::DeserializeOwned>(p: &Value, key: &str) -> R<T> {
    serde_json::from_value(p[key].clone()).map_err(|_| format!("Invalid {key}"))
}
fn s<'a>(p: &'a Value, key: &str) -> R<&'a str> {
    p[key].as_str().ok_or_else(|| format!("Missing {key}"))
}

fn research(method: &str, p: &Value) -> R<Value> {
    seq_shell::parallax::Request::named(method, p.clone())?.execute()
}

pub fn dispatch(api: &Arc<Api>, method: &str, p: &Value) -> R<Value> {
    Ok(match method {
        "parallax_investigate" | "parallax_investigate_git" | "parallax_replay" => {
            research(method, p)?
        }
        "witness_distinguish" | "witness_choose" | "witness_verify" => research(method, p)?,
        "account_status" => json!(api.account_status()?),
        "env_call" => api.env_call(s(p, "key")?, s(p, "command")?, get(p, "args")?)?,
        "browser_use" => {
            let events = api.events.clone();
            json!(block_on(api.browser_use(get(p, "choice")?, move || {
                events.emit("browser://listening", Value::Null)
            }))?)
        }
        "update_download" => json!(block_on(api.update_download(get(p, "release")?))?),
        "update_unpack" => json!(block_on(Api::update_unpack(
            get(p, "path")?,
            get(p, "version")?
        ))?),
        "handoff_send" => {
            let events = api.events.clone();
            let thread: i64 = get(p, "thread_id")?;
            let emit = Arc::new(move |author: &str, event: sequence_core::AgentEvent| {
                events.emit(
                    "thread://event",
                    json!({"thread_id":thread,"author":author,"event":event}),
                )
            });
            json!(block_on(api.handoff_send(thread, get(p, "text")?, emit))?)
        }
        "ticket_follow_up" => {
            let events = api.events.clone();
            let ticket: i64 = get(p, "id")?;
            let folder = get(p, "project")?;
            let emit = Arc::new(move |event: sequence_core::AgentEvent| {
                events.emit("ticket://event", json!({"id":ticket,"event":event}));
                true
            });
            json!(
                block_on(api.ticket_follow_up(ticket, get(p, "text")?, || folder, emit))
                    .map_err(|err| err.message)?
            )
        }
        "pilot_set" => json!(api
            .pilot_set(s(p, "id")?, &p["pilot"])
            .map_err(|err| err.message)?),
        "pilot_pause" => json!(api
            .pilot_pause(s(p, "id")?, get(p, "paused")?)
            .map_err(|err| err.message)?),
        "send_held" => {
            json!(api.send_held(get(p, "thread_id")?, get(p, "text")?, "me".into(), None))
        }
        "queue_list" => json!(api
            .queue_list(get(p, "thread_id")?)
            .map_err(|err| err.message)?),
        "queue_add" => json!(api
            .queue_add(get(p, "thread_id")?, s(p, "text")?)
            .map_err(|err| err.message)?),
        "queue_edit" => json!(api
            .queue_edit(get(p, "id")?, s(p, "text")?)
            .map_err(|err| err.message)?),
        "queue_remove" => json!(api.queue_remove(get(p, "id")?).map_err(|err| err.message)?),
        "queue_send_unattended" => json!(block_on(api.queue_send_unattended(
            get(p, "thread_id")?,
            get(p, "agent")?,
            get(p, "mode")?,
            get(p, "model")?,
            get(p, "effort")?,
            get(p, "project")?,
            get(p, "teammate")?,
            || false
        ))
        .map_err(|err| err.message)?),
        "thread_stage" => {
            let db = api.store.lock().map_err(seq_shell::e)?;
            let room = seq_shell::stage::room_of(&db, get(p, "thread")?).ok_or("No thread room")?;
            json!(db.room_stage_tabs(&room).map_err(seq_shell::e)?)
        }
        "save_thread_stage" => {
            api.save_thread_stage(get(p, "thread")?, get(p, "rows")?, |_| false)?;
            Value::Null
        }
        "auto_route" => json!(Api::auto_route(
            get(p, "prompt")?,
            get(p, "role")?,
            get(p, "available")?
        )),
        "cli_versions" => json!(Api::cli_versions()),
        "gate_hook_helper" => json!(Api::gate_hook_helper()),
        "limits_probe_wait" => json!(api.limits_probe_wait()),
        "control_put" => json!(api.control_put(get(p, "item")?, get(p, "project")?)?),
        "control_delete" => json!(api.control_delete(get(p, "id")?, get(p, "project")?)?),
        "connector_set_scope" => {
            json!(api.connector_set_scope(get(p, "id")?, get(p, "scope")?, get(p, "on")?)?)
        }
        "account_admit" => json!(api.account_admit(s(p, "key")?, s(p, "code")?)?),
        "account_revoke" => json!(api.account_revoke(s(p, "key")?)?),
        "account_set_url" => {
            api.account_set_url(s(p, "url")?)?;
            Value::Null
        }
        "account_signin_finish" => json!(api.account_signin_finish(s(p, "email")?, s(p, "code")?)?),
        "account_signin_start" => {
            api.account_signin_start(s(p, "email")?)?;
            Value::Null
        }
        "account_signout" => {
            api.account_signout()?;
            Value::Null
        }
        "account_url" => json!(api.account_url()?),
        "accounts_adopt_login" => json!(api.accounts_adopt_login(s(p, "provider")?)?),
        "accounts_login" => {
            api.accounts_login(s(p, "account_id")?)?;
            Value::Null
        }
        "accounts_refresh" => json!(api.accounts_refresh(s(p, "account_id")?)?),
        "accounts_remove" => json!(api.accounts_remove(s(p, "account_id")?)?),
        "accounts_rename" => json!(api.accounts_rename(s(p, "account_id")?, s(p, "name")?)?),
        "accounts_set_default" => json!(api.accounts_set_default(s(p, "account_id")?)?),
        "accounts_submit_code" => {
            api.accounts_submit_code(s(p, "provider")?, s(p, "code")?)?;
            Value::Null
        }
        "agent_add_local" => json!(Api::agent_add_local(
            get(p, "name")?,
            get(p, "command")?,
            get(p, "args")?
        )?),
        "agent_add_registry" => json!(block_on(Api::agent_add_registry(get(p, "id")?))?),
        "agent_custom_command" => json!(block_on(
            api.agent_custom_command(get(p, "kind")?, get(p, "command")?)
        )?),
        "agent_failover_get" => json!(api.agent_failover_get(get(p, "kind")?)?),
        "agent_failover_set" => json!(api.agent_failover_set(get(p, "kind")?, get(p, "chain")?)?),
        "agent_registry" => json!(block_on(Api::agent_registry())?),
        "agent_settings_get" => json!(block_on(Api::agent_settings_get())?),
        "agent_settings_set" => json!(api.agent_settings_set(get(p, "settings")?)?),
        "ask_trend" => json!(api.ask_trend(get(p, "thread")?)),
        "asks" => json!(api.asks()),
        "audit_log" => json!(api.audit_log(get(p, "limit")?)?),
        "automation_repos" => json!(api.automation_repos()?),
        "automation_run_now" => json!(api.automation_run_now(get(p, "id")?, get(p, "project")?)?),
        "automation_scheduler_status" => json!(Api::automation_scheduler_status()),
        "board_ask" => json!(
            block_on(api.board_ask(get(p, "question")?, get(p, "snapshot")?))
                .map_err(|err| err.message)?
        ),
        "browser_choice_get" => json!(Api::browser_choice_get()?),
        "browser_choice_set" => json!(Api::browser_choice_set(get(p, "choice")?)?),
        "browser_status" => json!(block_on(api.browser_status())?),
        "browser_stop" => {
            block_on(api.browser_stop(get(p, "thread_id")?))?;
            Value::Null
        }
        "chat_add_member" => {
            api.chat_add_member(get(p, "chat_id")?, get(p, "member")?)?;
            Value::Null
        }
        "chat_members" => json!(api.chat_members(get(p, "chat_id")?)?),
        "chat_invites" => json!(api.chat_invites(get(p, "chat_id")?)?),
        "chat_add_teammate" => {
            let chat_id = s(p, "chat_id")?;
            let member = api.chat_add_teammate(chat_id.into(), get(p, "teammate_id")?, None)?;
            if member.is_some() {
                api.events
                    .emit("chats://members", json!({"chat_id":chat_id}));
            }
            json!(member)
        }
        "chat_create" => {
            api.chat_create(get(p, "id")?, get(p, "title")?)?;
            Value::Null
        }
        "chat_invite_answer" => json!(api.chat_invite_answer(
            get(p, "chat_id")?,
            get(p, "member_id")?,
            get(p, "accept")?
        )?),
        "chat_invite_cancel" => {
            json!(api.chat_invite_cancel(get(p, "chat_id")?, get(p, "member_id")?)?)
        }
        "chat_invite_person" => {
            json!(api.chat_invite_person(get(p, "chat_id")?, get(p, "member")?, get(p, "by")?)?)
        }
        "chat_invite_resend" => {
            json!(api.chat_invite_resend(get(p, "chat_id")?, get(p, "member_id")?)?)
        }
        "chat_rename" => json!(api.chat_rename(get(p, "chat_id")?, get(p, "title")?)?),
        "chat_set_role" => {
            json!(api.chat_set_role(get(p, "chat_id")?, get(p, "member_id")?, get(p, "role")?)?)
        }
        "chat_set_topic" => json!(api.chat_set_topic(get(p, "chat_id")?, get(p, "topic")?)?),
        "cli_auto_update" => json!(api.cli_auto_update(get(p, "name")?, get(p, "on")?)?),
        "cli_update" => json!(block_on(api.cli_update(get(p, "name")?))?),
        "cli_updates" => json!(block_on(api.cli_updates())?),
        "compact_chat" => json!(block_on(api.compact_chat(get(p, "thread_id")?))?),
        "computer_frame" => json!(api
            .computer_frame(s(p, "who")?)
            .map_err(|err| err.message)?),
        "computer_pause" => json!(api.computer_pause(get(p, "paused")?)?),
        "computer_state" => json!(api.computer_state()),
        "connector_sign_in_cancel" => json!(api.connector_sign_in_cancel(get(p, "id")?)),
        // Connectors > GitHub: Nova's own GitHub sign-in (device flow), so GitHub connects with no token.
        "github_signed_in" => json!(seq_shell::github_app::here::signed_in()),
        "github_sign_in_start" => {
            json!(seq_shell::github_app::here::open_start()?.map(|p| json!({
                "user_code": p.user_code,
                "verification_uri": p.verification_uri,
                "expires_at_ms": p.expires_at_ms,
            })))
        }
        "github_sign_in_wait" => {
            seq_shell::github_app::here::open_wait()?;
            Value::Null
        }
        "github_sign_in_cancel" => json!(seq_shell::github_app::here::open_cancel()),
        "connector_test" => json!(block_on(api.connector_test(get(p, "id")?))?),
        "connector_launch" => json!(api.connector_launch(get(p, "id")?)?),
        "connector_try" => json!(block_on(
            api.connector_try(get(p, "draft")?, get(p, "secrets")?)
        )?),
        "connectors_import" => json!(block_on(api.connectors_import(
            get(p, "source")?,
            get(p, "names")?,
            get::<Option<_>>(p, "digests")?.unwrap_or_default(),
            get::<Option<_>>(p, "values")?.unwrap_or_default(),
            get(p, "agents")?
        ))?),
        "connectors_import_scan" => json!(block_on(api.connectors_import_scan())?),
        "connectors_import_show" => json!(block_on(api.connectors_import_show(
            get(p, "source")?,
            get(p, "name")?,
            get(p, "digest")?
        ))?),
        "connectors_strict_set" => json!(api.connectors_strict_set(get(p, "on")?)?),
        "control_list" => json!(api.control_list(get(p, "kind")?, get(p, "project")?)?),
        "control_run_mate" => json!(block_on(api.control_run_mate(
            get(p, "project")?,
            get(p, "item_id")?,
            get(p, "by")?
        ))?),
        "control_toggle" => {
            json!(api.control_toggle(get(p, "id")?, get(p, "enabled")?, get(p, "project")?)?)
        }
        "custom_presets" => json!(api.custom_presets()),
        "custom_providers" => json!(api.custom_providers()?),
        "decline_pending" => {
            json!(api.decline_pending(get(p, "thread_id")?, s(p, "question_id")?, s(p, "text")?))
        }
        "default_project" => json!(api
            .default_project(s(p, "workspace")?)
            .map_err(|err| err.message)?),
        "device_route" => json!(api.device_route(get(p, "thread_id")?)),
        "device_run_turn" => json!(api.device_run_turn(get(p, "device")?, get(p, "thread_id")?)?),
        "devices_account_start" => json!(api.devices_account_start()),
        "devices_account_start_seen" => {
            api.devices_account_start_seen()?;
            Value::Null
        }
        "devices_answer" => {
            api.devices_answer(get(p, "request")?, get(p, "yes")?)?;
            Value::Null
        }
        "devices_confirm" => {
            api.devices_confirm(get(p, "key")?, get(p, "yes")?)?;
            Value::Null
        }
        "devices_from_host" => json!(api.devices_from_host()),
        "devices_host" => json!(api.devices_host()),
        "devices_joined" => json!(api.devices_joined()),
        "devices_joined_seen" => {
            api.devices_joined_seen(get(p, "key")?)?;
            Value::Null
        }
        "devices_link_again" => json!(api.devices_link_again()?),
        "devices_link_over_ssh" => {
            block_on(api.devices_link_over_ssh(get(p, "host")?))?;
            Value::Null
        }
        "devices_pair" => json!(api.devices_pair()?),
        "devices_rejoin" => json!(api.devices_rejoin()),
        "devices_remove" => json!(api.devices_remove(get(p, "key")?)?),
        "devices_rename" => {
            api.devices_rename(get(p, "key")?, get(p, "name")?)?;
            Value::Null
        }
        "devices_set_folder" => {
            api.devices_set_folder(get(p, "folder")?)?;
            Value::Null
        }
        "devices_set_host" => {
            api.devices_set_host(get(p, "key")?)?;
            Value::Null
        }
        "devices_ssh_hosts" => json!(api.devices_ssh_hosts()?),
        "doc_comment" => json!(api.doc_comment(
            get(p, "uid")?,
            get(p, "from")?,
            get(p, "to")?,
            get(p, "text")?,
            get(p, "reply_to")?
        )?),
        "doc_comment_resolve" => {
            api.doc_comment_resolve(get(p, "uid")?, get(p, "id")?, get(p, "resolved")?)?;
            Value::Null
        }
        "doc_comments" => json!(api.doc_comments(get(p, "uid")?)?),
        "doc_create" => {
            json!(api.doc_create(get(p, "chat")?, get(p, "title")?, get(p, "text")?)?)
        }
        "doc_edit" => {
            api.doc_edit(
                get(p, "uid")?,
                get(p, "at")?,
                get(p, "delete")?,
                get(p, "insert")?,
            )?;
            Value::Null
        }
        "draft_get" => json!(api.draft_get(s(p, "route")?).map_err(|err| err.message)?),
        "drafts_list" => json!(api.drafts_list().map_err(|err| err.message)?),
        "failover_default_get" => json!(api.failover_default_get()?),
        "failover_default_set" => json!(api.failover_default_set(get(p, "enabled")?)?),
        "file_image" => block_on(Api::file_image(get(p, "path")?, get(p, "project")?))?,
        "file_preview" => json!(block_on(Api::file_preview(
            get(p, "path")?,
            get(p, "project")?
        ))?),
        "first_run" => json!(api.first_run()?),
        "first_run_set_done" => {
            api.first_run_set_done(get(p, "done")?)?;
            Value::Null
        }
        "gate_hook_install" => json!(block_on(
            api.gate_hook_install(get(p, "confirm")?, get(p, "project")?)
        )?),
        "gate_hook_remove" => json!(block_on(Api::gate_hook_remove(get(p, "project")?))?),
        "gate_hook_status" => json!(block_on(Api::gate_hook_status(get(p, "project")?))?),
        "gate_run_now" => json!(block_on(api.gate_run_now(
            get(p, "id")?,
            get(p, "branch")?,
            get(p, "project")?
        ))?),
        "gates_list" => json!(api.gates_list(get(p, "project")?)?),
        "github_import_note" => {
            api.github_import_note(get(p, "repo")?, get(p, "folder")?)?;
            Value::Null
        }
        "gmail_import_count" => json!(block_on(api.gmail_import_count(get(p, "pick")?))?),
        "gmail_import_labels" => json!(block_on(api.gmail_import_labels())?),
        "gmail_import_run" => json!(block_on(api.gmail_import_run(get(p, "pick")?))?),
        "gmail_import_source" => json!(api.gmail_import_source()?),
        "group_add_teammate" => json!(api.group_add_teammate(
            get(p, "thread_id")?,
            get(p, "teammate_id")?,
            get(p, "by")?
        )?),
        "handoff_messages" => json!(api
            .handoff_messages(get(p, "thread_id")?)
            .map_err(|err| err.message)?),
        "handoff_preview" => json!(api.handoff_preview(
            get(p, "thread_id")?,
            s(p, "agent")?,
            get::<Option<String>>(p, "model")?.as_deref(),
            get::<Option<String>>(p, "effort")?.as_deref()
        )?),
        "history_sources" => json!(Api::history_sources()),
        "keep_awake" => json!(api.keep_awake()),
        "keep_awake_set" => {
            api.keep_awake_set(get(p, "on")?)?;
            Value::Null
        }
        "leave_go" => {
            block_on(api.leave_go(get(p, "thread_id")?))?;
            Value::Null
        }
        "leave_this" => json!(block_on(api.leave_this(
            get(p, "text")?,
            get(p, "project")?,
            get(p, "agent")?,
            get(p, "plan_first")?
        ))?),
        "members_accept" => json!(api.members_accept(
            get(p, "code")?,
            get(p, "me")?,
            get(p, "name")?,
            get(p, "share")?
        )?),
        "members_accept_relay" => json!(api.members_accept_relay(
            get(p, "code")?,
            get(p, "me")?,
            get(p, "name")?,
            get(p, "share")?
        )?),
        "members_invite" => json!(api.members_invite(
            get(p, "project")?,
            get(p, "by")?,
            get(p, "invitee")?,
            get(p, "role")?
        )?),
        "members_list" => json!(api.members_list(get(p, "project")?)?),
        "members_remove" => {
            json!(api.members_remove(get(p, "project")?, get(p, "by")?, get(p, "member_id")?)?)
        }
        "memory_forget" => json!(api.memory_forget(get(p, "id")?)?),
        "memory_pin" => json!(api.memory_pin(get(p, "id")?, get(p, "pinned")?)?),
        "memory_recalled" => json!(api.memory_recalled(get(p, "thread_id")?)?),
        "memory_restore" => json!(api.memory_restore(get(p, "id")?)?),
        "memory_scan_secrets" => json!(Api::memory_scan_secrets(get(p, "body")?)),
        "models_refresh" => {
            let ids = crate::views::refresh_providers(api, get(p, "providers")?)?;
            json!(block_on(api.models_refresh(get(p, "force")?, Some(ids)))?)
        }
        "name_thread" => json!(block_on(api.name_thread(
            get(p, "thread_id")?,
            get(p, "prompt")?,
            get(p, "reply")?
        ))),
        "oauth_cancel" => {
            api.oauth_cancel(s(p, "state")?)?;
            Value::Null
        }
        "oauth_finish" => json!(api.oauth_finish(s(p, "state")?)?),
        "oauth_start" => json!(api.oauth_start(s(p, "provider")?)?),
        "peer_sas_code" => json!(api.peer_sas_code(get(p, "peer_key")?)?),
        "peer_wake_redial" => json!(api.peer_wake_redial()?),
        "pilot_body_describe" => json!(block_on(
            api.pilot_body_describe(get(p, "description")?, get(p, "repair")?)
        )
        .map_err(|err| err.message)?),
        "pilot_defaults_get" => json!(api.pilot_defaults_get().map_err(|err| err.message)?),
        "pilot_defaults_set" => json!(api
            .pilot_defaults_set(&get(p, "defaults")?)
            .map_err(|err| err.message)?),
        "pilot_grant_connector" => json!(api.pilot_grant_connector(
            get(p, "pilot_id")?,
            get(p, "connector_id")?,
            get(p, "scopes")?
        )?),
        "project_clone" | "clone_repo" => json!(block_on(
            api.project_clone(get(p, "source")?, get(p, "parent")?)
        )?),
        "project_create" | "new_local_project" => json!(block_on(
            api.project_create(get(p, "name")?, get(p, "parent")?)
        )?),
        "project_failover_get" => json!(api.project_failover_get(get(p, "project")?)?),
        "project_failover_order_get" => json!(api.project_failover_order_get(get(p, "project")?)?),
        "project_failover_order_set" => {
            json!(api.project_failover_order_set(get(p, "order")?, get(p, "project")?)?)
        }
        "project_failover_set" => {
            json!(api.project_failover_set(get(p, "enabled")?, get(p, "project")?)?)
        }
        "project_remove" => json!(api.project_remove(get(p, "id")?)?),
        "project_set_look" => {
            json!(api.project_set_look(get(p, "id")?, get(p, "icon")?, get(p, "color")?)?)
        }
        "project_set_style" => json!(api.project_set_style(get(p, "id")?, get(p, "plain")?)?),
        "proof_for_doc" => json!(block_on(
            api.proof_for_doc(get(p, "thread_id")?, get(p, "doc")?)
        )?),
        "proof_output" => json!(block_on(
            api.proof_output(get(p, "thread_id")?, get(p, "step")?)
        )?),
        "provider_env" => json!(api.provider_env(get(p, "kind")?)?),
        "provider_env_secure" => {
            api.provider_env_secure(get(p, "kind")?, get(p, "name")?)?;
            Value::Null
        }
        "provider_env_set" => {
            api.provider_env_set(
                get(p, "kind")?,
                get(p, "name")?,
                get(p, "value")?,
                get(p, "secret")?,
            )?;
            Value::Null
        }
        "provider_install_cancel" => {
            api.provider_install_cancel(s(p, "operation_id")?)?;
            Value::Null
        }
        "provider_install_remove" => {
            api.provider_install_remove(s(p, "provider")?)?;
            Value::Null
        }
        "provider_install_start" => json!(api.provider_install_start(s(p, "provider")?)?),
        "provider_launch_args" => json!(api.provider_launch_args(get(p, "kind")?)?),
        "provider_launch_args_set" => {
            json!(api.provider_launch_args_set(get(p, "kind")?, get(p, "text")?)?)
        }
        "agent_command" => json!(api.agent_command(s(p, "provider")?)?),
        "provider_program" => json!(api.provider_program(get(p, "kind")?)?),
        "provider_program_set" => {
            json!(api.provider_program_set(get(p, "kind")?, get(p, "path")?)?)
        }
        "provider_status" => json!(api.provider_status()),
        "provider_status_check_one" => json!(api.provider_status_check_one(s(p, "kind")?)),
        "provider_test_run_kind" => {
            api.provider_test_run_kind(
                s(p, "kind")?,
                get::<Option<String>>(p, "model")?.as_deref(),
            )?;
            Value::Null
        }
        "queue_send" => json!(api
            .queue_send(get(p, "thread_id")?, s(p, "text")?, get(p, "verb")?)
            .map_err(|err| err.message)?),
        "queue_send_queued" => {
            api.queue_send_queued(get(p, "thread_id")?, get(p, "id")?, get(p, "verb")?)
                .map_err(|err| err.message)?;
            Value::Null
        }
        "recall_memory" => json!(api.recall_memory(
            get(p, "query")?,
            get(p, "project")?,
            get(p, "chat")?,
            get(p, "thread")?
        )?),
        "relay_add_contact" => json!(api.relay_add_contact(get(p, "card")?)?),
        "relay_card" => json!(api.relay_card()?),
        "relay_poll" => json!(api.relay_poll()?),
        "relay_set_url" => {
            api.relay_set_url(get(p, "url")?)?;
            Value::Null
        }
        "remote_reads_held" => json!(api.remote_reads_held()?),
        "repo_branches" => json!(api.repo_branches(get(p, "folder")?)?),
        "routine_approval_answer" => {
            json!(api.routine_approval_answer(get(p, "id")?, get(p, "allow")?)?)
        }
        "routine_approval_page" => {
            json!(api.routine_approval_page(get(p, "after_id")?, get(p, "limit")?)?)
        }
        "routine_approvals" => json!(api.routine_approvals()?),
        "routine_run_now" => {
            api.routine_run_now(s(p, "id")?)?;
            Value::Null
        }
        "routine_trigger" => {
            api.routine_trigger(get(p, "event_name")?)?;
            Value::Null
        }
        "thread_mark_seen" => json!(api
            .thread_mark_seen(get(p, "thread_id")?, p["message_id"].as_i64())
            .map_err(|err| err.message)?),
        "routines_seen" => {
            api.routines_seen()?;
            Value::Null
        }
        "routines_set_brake" => json!(api.routines_set_brake(get(p, "hours")?)?),
        "routines_set_hold" => json!(api.routines_set_hold(get(p, "hours")?)?),
        "routines_state" => json!(api.routines_state()),
        "rules_files" => json!(block_on(Api::rules_files(get(p, "project")?))?),
        "rules_save" => json!(block_on(Api::rules_save(
            get(p, "path")?,
            get(p, "text")?,
            get(p, "project")?
        ))?),
        "run_receipt" => json!(api.run_receipt(get(p, "thread_id")?)?),
        "sandbox_restart" => json!(api
            .sandbox_restart(s(p, "id")?)
            .map_err(|err| err.message)?),
        "sandbox_setup" => {
            json!(block_on(api.sandbox_setup(s(p, "id")?, get(p, "allow")?))
                .map_err(|err| err.message)?)
        }
        "session_prompt" => {
            json!(
                block_on(api.session_prompt(get(p, "session_id")?, s(p, "text")?, s(p, "who")?))
                    .map_err(|err| err.message)?
            )
        }
        "session_start" => json!(api.session_start(
            get(p, "lead")?,
            s(p, "agent")?,
            s(p, "prompt")?,
            get::<Option<String>>(p, "device")?.as_deref(),
            get(p, "mode")?
        )?),
        "set_thread_namer" => {
            api.set_thread_namer(get::<Option<String>>(p, "agent")?.as_deref())?;
            Value::Null
        }
        "sheet_create" => json!(api.sheet_create(
            get(p, "chat")?,
            get(p, "title")?,
            get(p, "rows")?,
            get(p, "cols")?
        )?),
        "sheet_delete" => {
            api.sheet_delete(
                get(p, "uid")?,
                get(p, "axis")?,
                get(p, "at")?,
                get(p, "count")?,
            )?;
            Value::Null
        }
        "sheet_insert" => {
            api.sheet_insert(
                get(p, "uid")?,
                get(p, "axis")?,
                get(p, "at")?,
                get(p, "count")?,
            )?;
            Value::Null
        }
        "sheet_read" => json!(api.sheet_read(get(p, "uid")?)?),
        "sheet_set" => {
            api.sheet_set(
                get(p, "uid")?,
                get(p, "row")?,
                get(p, "col")?,
                get(p, "value")?,
            )?;
            Value::Null
        }
        "sidebar_layout_get" => json!(api
            .sidebar_layout_get(get(p, "workspace")?, get(p, "person")?)
            .map_err(|err| err.message)?),
        "skill_create" => json!(block_on(Api::skill_create(
            get(p, "name")?,
            get(p, "description")?,
            get(p, "scope")?,
            get(p, "project")?
        ))?),
        "skill_remove" => {
            block_on(Api::skill_remove(
                get(p, "scope")?,
                get(p, "dir")?,
                get(p, "project")?,
            ))?;
            Value::Null
        }
        "skill_set_enabled" => json!(block_on(Api::skill_set_enabled(
            get(p, "scope")?,
            get(p, "dir")?,
            get(p, "enabled")?,
            get(p, "project")?
        ))?),
        "skills_import" => json!(block_on(Api::skills_import(
            get(p, "source")?,
            get(p, "scope")?,
            get(p, "dir")?,
            get(p, "project")?
        ))?),
        "skills_import_scan" => json!(block_on(Api::skills_import_scan(get(p, "project")?))?),
        "skills_list" => json!(block_on(Api::skills_list(get(p, "project")?))?),
        "slash_commands" => json!(Api::slash_commands()
            .iter()
            .map(|c| json!({"name":c.name,"args":c.args,"summary":c.summary}))
            .collect::<Vec<_>>()),
        "slash_parse" => json!(Api::slash_parse(s(p, "text")?).map_err(|err| err.message)?),
        "slides_comment" => json!(api.slides_comment(
            get(p, "uid")?,
            get(p, "page")?,
            get(p, "x")?,
            get(p, "y")?,
            get(p, "text")?,
            get(p, "reply_to")?
        )?),
        "slides_create" => {
            json!(api.slides_create(get(p, "chat")?, get(p, "title")?, get(p, "path")?)?)
        }
        "slides_read" => json!(api.slides_read(get(p, "uid")?)?),
        "start_at_login" => json!(api.start_at_login()),
        "start_at_login_set" => {
            api.start_at_login_set(get(p, "on")?)?;
            Value::Null
        }
        "stop_agent" => {
            api.stop_agent(get(p, "thread_id")?, get(p, "run_id")?);
            Value::Null
        }
        "subscription_connect" => json!(block_on(api.subscription_connect(get(p, "id")?))?),
        "subscription_connectors" => json!(block_on(api.subscription_connectors())?),
        "subscription_import_status" => json!(api.subscription_import_status(get(p, "task")?)?),
        "team_invite" => json!(api.team_invite(get(p, "role")?)?),
        "team_pack_install" => json!(api.team_pack_install(
            get(p, "pack_id")?,
            api.live.get().map(|l| l.home.as_path()),
            s(p, "person")?
        )?),
        "team_packs" => json!(Api::team_packs()),
        "team_remove" => json!(api.team_remove(get(p, "member_key")?)?),
        "team_set_role" => json!(api.team_set_role(get(p, "member_key")?, get(p, "role")?)?),
        "team_start" => json!(api.team_start(get(p, "name")?)?),
        "teammate_ask" => json!(api.teammate_ask(
            get(p, "thread_id")?,
            get(p, "teammate")?,
            get(p, "prompt")?,
            get(p, "mode")?
        )?),
        "teammate_memory_clear" => json!(api.teammate_memory_clear(get(p, "id")?)?),
        "teammate_memory_list" => json!(api.teammate_memory_list(get(p, "id")?)?),
        "teammate_memory_remove" => {
            json!(api.teammate_memory_remove(get(p, "id")?, get(p, "entry")?)?)
        }
        "teammate_remove" => json!(api.teammate_remove(get(p, "id")?)?),
        "teammates_agents_list" => json!(api.teammates_agents_list(get(p, "project")?)?),
        "thread_computers" => json!(api.thread_computers()?),
        "thread_delete" => json!(api.thread_delete(get(p, "thread_id")?)?),
        "thread_fork" => json!(block_on(api.thread_fork(get(p, "thread_id")?))?),
        "thread_handoff" => json!(api.thread_handoff(get(p, "thread_id")?, get(p, "to")?)?),
        "thread_namer" => json!(api.thread_namer()),
        "thread_namers" => json!(api.thread_namers()),
        "thread_pr_panel" => json!(block_on(api.thread_pr_panel(get(p, "thread_id")?))?),
        "pr_merge" => json!(block_on(api.pr_merge(
            get(p, "thread_id")?,
            get(p, "url")?,
            get(p, "head")?,
            get(p, "base")?,
            get(p, "method")?,
            get(p, "delete_branch")?,
            get(p, "delete_branch_default")?,
        ))?),
        "pr_check_log" => json!(block_on(
            api.pr_check_log(get(p, "thread_id")?, get(p, "url")?)
        )?),
        "thread_pr_watch" => json!(block_on(
            api.thread_pr_watch(get(p, "thread_id")?, get(p, "on")?)
        )?),
        "thread_pr_watch_state" => json!(api.thread_pr_watch_state(get(p, "thread_id")?)?),
        "thread_rename" => json!(api.thread_rename(get(p, "thread_id")?, get(p, "title")?)?),
        "thread_sessions" => json!(api.thread_sessions(get(p, "thread_id")?)?),
        "thread_set_archived" => {
            json!(api.thread_set_archived(get(p, "thread_id")?, get(p, "archived")?)?)
        }
        "thread_set_color" => json!(api.thread_set_color(get(p, "thread_id")?, get(p, "color")?)?),
        "thread_set_pinned" => {
            json!(api.thread_set_pinned(get(p, "thread_id")?, get(p, "pinned")?)?)
        }
        "thread_set_topic" => json!(api.thread_set_topic(get(p, "thread_id")?, get(p, "topic")?)?),
        "thread_set_worktree_base" => {
            api.thread_set_worktree_base(get(p, "thread_id")?, get(p, "base")?)?;
            Value::Null
        }
        "thread_settle" => json!(api.thread_settle(get(p, "thread_id")?, get(p, "settled")?)?),
        "thread_settle_summary" => json!(api.thread_settle_summary(get(p, "thread_id")?)?),
        "thread_switch_now" => {
            Api::thread_switch_now(get(p, "thread_id")?);
            Value::Null
        }
        "thread_limit_targets" => json!(api.thread_limit_targets(get(p, "thread_id")?)?),
        "thread_limit_switch" => {
            api.thread_limit_switch(get(p, "thread_id")?, get(p, "to")?)?;
            Value::Null
        }
        "thread_auto_resume" => json!(api.thread_auto_resume(get(p, "thread_id")?, get(p, "on")?)?),
        "tickets_file" => json!(api
            .tickets_file(get(p, "thread_id")?, get(p, "rows")?)
            .map_err(|err| err.message)?),
        "tickets_propose" => json!(block_on(
            api.tickets_propose(get(p, "thread_id")?, get(p, "pilot")?)
        )
        .map_err(|err| err.message)?),
        "tool_switches_get" => json!(api.tool_switches_get()?),
        "tool_switches_set" => {
            json!(api.tool_switches_set(get(p, "browser")?, get(p, "computer")?)?)
        }
        "tools_agents" => json!(api.tools_agents()),
        "tools_remove" => json!(api.tools_remove(get(p, "id")?)?),
        "tools_through" => json!(block_on(api.tools_through())),
        "tools_through_pick" => {
            json!({"url": api.tools_through_pick(get(p, "service")?, get(p, "agent")?)?})
        }
        "tools_through_remove" => {
            use seq_shell::through_agents::Removal;
            match block_on(api.tools_through_remove(get(p, "service")?, get(p, "agent")?))? {
                Removal::Removed => json!({"removed":true}),
                Removal::OnPage(url) => json!({"removed":false,"url":url}),
            }
        }
        "update_check" => {
            let c = block_on(Api::update_check(get(p, "current")?))?;
            json!({"releases":c.releases,"newer":c.newer,"refused":c.refused})
        }
        "usage_by_person" => json!(api.usage_by_person(get(p, "from")?, get(p, "to")?)?),
        "v2_memory_snapshot" => json!(api.v2_memory_snapshot()?),
        "v2_mesh_threads" => {
            let id = get::<Option<String>>(p, "preview_thread")?
                .map(|s| s.parse::<i64>().map_err(|_| "Invalid preview thread"))
                .transpose()?;
            json!(api.v2_mesh_threads(id)?)
        }
        "v2_set_model_effort" => {
            api.v2_set_model_effort(get(p, "provider")?, get(p, "model")?, get(p, "effort")?)?;
            Value::Null
        }
        "v2_set_model_speed" => {
            if get::<Option<String>>(p, "machine")?.is_some_and(|m| m != "local") {
                return Err("Choose a speed in a local chat.".into());
            }
            api.v2_set_model_speed(
                get(p, "provider")?,
                get(p, "model")?,
                get(p, "speed")?,
                get(p, "thread_id")?,
            )?;
            Value::Null
        }
        "workspace_link_project" => json!(api.workspace_link_project(
            get(p, "workspace")?,
            get(p, "by")?,
            get(p, "project")?
        )?),
        "workspace_link_repo" => {
            json!(api.workspace_link_repo(get(p, "workspace")?, get(p, "by")?, get(p, "repo")?)?)
        }
        "workspace_policy_get" => {
            json!(api.workspace_policy_get(get(p, "workspace")?, get(p, "person")?)?)
        }
        "workspace_policy_set" => json!(api.workspace_policy_set(
            get(p, "workspace")?,
            get(p, "by")?,
            get(p, "policy")?
        )?),
        "worktree_diff" => json!(block_on(api.worktree_diff(get(p, "thread_id")?))?),
        "worktree_discard" => json!(block_on(
            api.worktree_discard(get(p, "thread_id")?, get(p, "force")?)
        )?),
        "worktree_list" => json!(block_on(api.worktree_list(get(p, "project")?))?),
        "worktree_merge" => json!(block_on(api.worktree_merge(get(p, "thread_id")?))?),
        "ws_people" => json!(api.ws_people(get(p, "workspace")?)?),
        _ => return Err("Unknown method".into()),
    })
}

#[cfg(test)]
#[test]
fn research_ipc_keeps_command_arguments_out_of_witness_calls() {
    let cases = json!({"cases":[[2, "x", 2, 1], [1, "y", 0, 1]]});
    let w = research("witness_distinguish", &cases).unwrap();
    assert_eq!(w, json!({"given":"y","left":0,"right":1}));
    let probe = research(
        "witness_choose",
        &json!({"witness":w,"choice":"right","when":"test","preserve":["id"],"within_ms":2}),
    )
    .unwrap();
    let verify = json!({"probe":probe,"out":1,"before":{},"after":{},"elapsed_ms":2});
    assert_eq!(research("witness_verify", &verify).unwrap(), true);
    let replay = json!({"spec":{"argv":[]},"expected_code":0});
    assert!(research("witness_verify", &replay).is_err());
    assert!(research("parallax_replay", &replay)
        .unwrap_err()
        .contains("missing command"));
    for method in [
        "parallax_investigate",
        "parallax_investigate_git",
        "parallax_replay",
    ] {
        assert!(research(method, &cases).is_err());
    }
}

#[cfg(test)]
pub fn test_api() -> (tempfile::TempDir, Arc<Api>) {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
    let api = Arc::new(Api {
        store: Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::store::Store::open(dir.path().join("sequence.db")).unwrap(),
        )),
        trace_db_path: None,
        hub,
        socket: Default::default(),
        runs: Default::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    (dir, api)
}

#[cfg(test)]
#[test]
fn remote_pickers_cannot_clear_a_local_speed() {
    let (_dir, api) = test_api();
    let (here, away) = {
        let s = api.store.lock().unwrap();
        let here = s.create_thread("Here", "claude", None).unwrap();
        let away = s.create_thread("Away", "claude", None).unwrap();
        s.resolve_or_create_room(
            away,
            None,
            sequence_core::ids::RoomKind::CodeThread,
            Some("offline"),
            None,
        )
        .unwrap();
        (here, away)
    };
    let clear = |machine: &str, thread: Option<i64>| {
        dispatch(
            &api,
            "v2_set_model_speed",
            &json!({"machine":machine, "thread_id":thread.map(|id| id.to_string()), "provider":"claude", "model":"opus", "speed":""}),
        )
    };
    assert!(clear("local", Some(here)).is_ok());
    let saved = r#"{"claude/opus":"fast"}"#;
    api.store
        .lock()
        .unwrap()
        .set_kv("v2.model_speeds", saved)
        .unwrap();
    assert!(clear("offline", None).is_err());
    assert!(clear("local", Some(away)).is_err());
    assert!(clear("local", Some(-1)).is_err());
    assert_eq!(
        api.store
            .lock()
            .unwrap()
            .kv("v2.model_speeds")
            .unwrap()
            .as_deref(),
        Some(saved)
    );
    clear("local", Some(here)).unwrap();
    assert_eq!(
        api.store
            .lock()
            .unwrap()
            .kv("v2.model_speeds")
            .unwrap()
            .as_deref(),
        Some("{}")
    );
}

/// The app marks a channel or Pilot seen up to the row it showed: a message that came after that read stays unread.
#[cfg(test)]
#[test]
fn seen_marks_only_up_to_the_row_the_screen_showed() {
    let (_dir, api) = test_api();
    let (t, shown) = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("general", "", None).unwrap();
        let shown = s
            .add_message_by(t, "user", "text", "hi how are you guys", Some("maya"))
            .unwrap();
        s.add_message_by(t, "user", "text", "came after the screen", Some("maya"))
            .unwrap();
        (t, shown)
    };
    let u = dispatch(
        &api,
        "thread_mark_seen",
        &json!({"thread_id": t, "message_id": shown}),
    )
    .unwrap();
    assert_eq!(
        (&u["last_seen_id"], &u["unread"]),
        (&json!(shown), &json!(1))
    );
}

#[cfg(test)]
#[test]
fn the_preview_lookup_can_select_a_side_thread_without_listing_it_in_the_sidebar() {
    let (_dir, api) = test_api();
    let (parent, child, uid) = {
        let db = api.store.lock().unwrap();
        let parent = db.create_thread("Parent", "codex", None).unwrap();
        let child = db.create_thread("Side", "codex", Some(parent)).unwrap();
        let room = db.room_by_thread_id(child).unwrap().unwrap();
        (parent.to_string(), child.to_string(), room.room_uid)
    };
    let rows = |args| {
        let mesh = dispatch(&api, "v2_mesh_threads", &args).unwrap();
        mesh["projects"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p["threads"].as_array().unwrap().iter().cloned())
            .collect::<Vec<_>>()
    };
    let sidebar = rows(json!({}));
    assert_eq!(sidebar.len(), 1);
    assert_eq!(sidebar[0]["thread_id"], parent);
    let selected = rows(json!({"preview_thread":child}));
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0]["thread_id"], child);
    assert_eq!(selected[0]["preview_uid"], uid);
    assert!(rows(json!({"preview_thread":"999"})).is_empty());
    let remote = {
        let db = api.store.lock().unwrap();
        let parent_id = parent.parse().unwrap();
        db.create_remote_task_on(
            "Remote",
            "codex",
            parent_id,
            None,
            "show it",
            "",
            Some("Studio"),
            None,
        )
        .unwrap()
        .0
    };
    assert!(
        rows(json!({"preview_thread":remote.to_string()})).is_empty(),
        "the delegated thread has no authorized preview owner"
    );
}

#[cfg(test)]
#[test]
fn a_thread_pinned_to_a_linked_computer_cannot_offer_local_loopback() {
    let (_dir, api) = test_api();
    let id = api
        .store
        .lock()
        .unwrap()
        .create_thread("Pinned", "codex", None)
        .unwrap();
    let lookup = || {
        dispatch(
            &api,
            "v2_mesh_threads",
            &json!({"preview_thread":id.to_string()}),
        )
        .unwrap()
    };
    let pin = |key| {
        api.store
            .lock()
            .unwrap()
            .set_kv(&format!("run_on:{id}"), key)
            .unwrap()
    };
    pin("linked");
    assert_eq!(lookup()["projects"], json!([]));
    pin("");
    assert_eq!(lookup()["projects"][0]["threads"][0]["this_machine"], true);
}
