-- The schema (no rows) of a real Sequence store at user_version 39, as sqlite_master holds it.
CREATE TABLE threads(
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
  parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, kind TEXT NOT NULL DEFAULT 'chat', project TEXT, topic TEXT NOT NULL DEFAULT 'chat', archived INTEGER NOT NULL DEFAULT 0, location TEXT NOT NULL DEFAULT 'local', worktree TEXT, worktree_repo TEXT, pinned INTEGER NOT NULL DEFAULT 0);
CREATE TABLE messages(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  role TEXT NOT NULL, kind TEXT NOT NULL, body TEXT NOT NULL, created_at INTEGER NOT NULL, author TEXT);
CREATE TABLE usage(
  agent TEXT NOT NULL, day TEXT NOT NULL, runs INTEGER NOT NULL DEFAULT 0, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0, cache_creation_tokens INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(agent, day));
CREATE TABLE artifacts(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, key TEXT NOT NULL,
  version INTEGER NOT NULL, title TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL, language TEXT NOT NULL,
  content TEXT NOT NULL, added INTEGER NOT NULL DEFAULT 0, removed INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, size INTEGER NOT NULL DEFAULT 0, sha256 TEXT NOT NULL DEFAULT '', truncated INTEGER NOT NULL DEFAULT 0,
  UNIQUE(thread_id, key, version));
CREATE TABLE approval_rules(rule TEXT PRIMARY KEY, created_at INTEGER NOT NULL);
CREATE TABLE project_settings(
  project TEXT PRIMARY KEY, failover INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL, failover_order TEXT);
CREATE TABLE chats(id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL, topic TEXT NOT NULL DEFAULT 'chat');
CREATE TABLE chat_members(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL,
  agent TEXT, origin_how TEXT, origin_member TEXT, added_at INTEGER NOT NULL, PRIMARY KEY(chat_id, id));
CREATE TABLE chat_usage(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, billed_to TEXT NOT NULL, agent_member TEXT NOT NULL,
  day TEXT NOT NULL, runs INTEGER NOT NULL DEFAULT 0, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(chat_id, billed_to, agent_member, day));
CREATE TABLE recalls(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, turn_at INTEGER NOT NULL, memory_id INTEGER NOT NULL,
  why TEXT NOT NULL, packed INTEGER NOT NULL DEFAULT 1, rank INTEGER NOT NULL, PRIMARY KEY(thread_id, turn_at, memory_id));
CREATE TABLE control_items(
  project TEXT NOT NULL, id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '',
  agent TEXT NOT NULL DEFAULT '', enabled INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY(project, id));
CREATE TABLE gates(
  project TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, event TEXT NOT NULL, branch TEXT NOT NULL,
  command TEXT NOT NULL, timeout_secs INTEGER NOT NULL DEFAULT 120, blocking INTEGER NOT NULL DEFAULT 1,
  enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, run_on_settle INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(project, id));
CREATE TABLE gate_runs(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, gate_id TEXT NOT NULL, gate_name TEXT NOT NULL, event TEXT NOT NULL,
  branch TEXT NOT NULL, sha TEXT NOT NULL DEFAULT '', command TEXT NOT NULL, exit_code INTEGER, outcome TEXT NOT NULL,
  blocked INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0, output TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT 'hook', at INTEGER NOT NULL);
CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE chat_roles(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, member_id TEXT NOT NULL, role TEXT NOT NULL,
  PRIMARY KEY(chat_id, member_id));
CREATE TABLE proof_steps(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, msg_id INTEGER NOT NULL, doc TEXT NOT NULL DEFAULT '',
  tool_id TEXT, agent TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '', exit_code INTEGER, output_sha256 TEXT,
  duration_ms INTEGER, output_bytes INTEGER, output TEXT, stored_sha256 TEXT, cut INTEGER NOT NULL DEFAULT 0,
  at INTEGER NOT NULL, PRIMARY KEY(thread_id, msg_id));
CREATE TABLE handoffs(
  id INTEGER PRIMARY KEY, from_thread INTEGER NOT NULL, to_thread INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  stage TEXT NOT NULL DEFAULT '', body TEXT NOT NULL, depth INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'pending', claim TEXT, created_at INTEGER NOT NULL, delivered_at INTEGER);
CREATE TABLE handoff_stages(
  root INTEGER NOT NULL, stage TEXT NOT NULL, owner INTEGER NOT NULL, PRIMARY KEY(root, stage));
CREATE TABLE teammates(id TEXT PRIMARY KEY, profile TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE routine_runs(
  id INTEGER PRIMARY KEY, teammate TEXT NOT NULL, trigger TEXT NOT NULL, status TEXT NOT NULL, thread_id INTEGER,
  note TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL, ended_at INTEGER);
CREATE TABLE app_kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE held_approvals(
  id INTEGER PRIMARY KEY, ask_id TEXT NOT NULL, run_id TEXT NOT NULL, thread_id INTEGER, teammate TEXT NOT NULL DEFAULT '',
  tool TEXT NOT NULL, label TEXT NOT NULL, input TEXT NOT NULL DEFAULT 'null', asked_at INTEGER NOT NULL,
  deadline INTEGER NOT NULL, live INTEGER NOT NULL DEFAULT 1, state TEXT NOT NULL DEFAULT 'pending', decided_at INTEGER);
CREATE TABLE connectors(id TEXT PRIMARY KEY, profile TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE teammate_memory(
  id INTEGER PRIMARY KEY, teammate TEXT NOT NULL, scope TEXT NOT NULL, text TEXT NOT NULL, source_chat INTEGER,
  uses INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE run_messages(
  run_id TEXT NOT NULL, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  msg_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  PRIMARY KEY(run_id, thread_id, msg_id));
CREATE TABLE remote_tasks(
  task_id TEXT PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  parent_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, agent TEXT NOT NULL, title TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('pending','completed','failed','unknown')),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, terminal_outcome TEXT,
  peer_key TEXT, chat_id TEXT, run_id TEXT, message_id TEXT);
CREATE TABLE recall_cursors(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, cursor TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE turn_digests(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, turn INTEGER NOT NULL, first_msg INTEGER NOT NULL,
  line TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(thread_id, first_msg));
CREATE TABLE run_artifacts(
  run_id TEXT NOT NULL, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  artifact_id INTEGER NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  PRIMARY KEY(run_id, thread_id, artifact_id));
CREATE TABLE automation_runs(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, automation_id TEXT NOT NULL, occurrence_id TEXT NOT NULL,
  scheduled_at INTEGER NOT NULL, status TEXT NOT NULL, lease_until INTEGER, started_at INTEGER NOT NULL,
  ended_at INTEGER, thread_id INTEGER, note TEXT NOT NULL DEFAULT '', item_updated_at INTEGER NOT NULL DEFAULT 0,
  item_data TEXT NOT NULL DEFAULT '{}',
  UNIQUE(project, automation_id, occurrence_id));
CREATE TABLE settle_summaries(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, run_id TEXT NOT NULL,
  body TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(thread_id, run_id));
CREATE TABLE project_members(
  project TEXT NOT NULL, member_id TEXT NOT NULL, name TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT,
  joined_at INTEGER NOT NULL, PRIMARY KEY(project, member_id));
CREATE TABLE invite_links(
  code TEXT PRIMARY KEY, project TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT NOT NULL, max_uses INTEGER NOT NULL,
  uses INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'open', created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
CREATE TABLE project_invites(
  code TEXT PRIMARY KEY, project TEXT NOT NULL, invitee TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, accepted_by TEXT,
  decided_at INTEGER);
CREATE TABLE shared_agents(
  project TEXT NOT NULL, owner TEXT NOT NULL, teammate_id TEXT NOT NULL, profile TEXT NOT NULL, shared_at INTEGER NOT NULL,
  PRIMARY KEY(project, owner, teammate_id));
CREATE TABLE workspaces(id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL, icon_id TEXT NOT NULL DEFAULT 'initial');
CREATE TABLE workspace_projects(workspace TEXT NOT NULL, project TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, project));
CREATE TABLE workspace_repos(workspace TEXT NOT NULL, repo TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, repo));
CREATE TABLE workspace_links(workspace TEXT NOT NULL, other TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, other));
CREATE TABLE contacts(id TEXT PRIMARY KEY, name TEXT NOT NULL, relay_box TEXT, added_at INTEGER NOT NULL);
CREATE TABLE "memory"(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
  source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
  project TEXT NOT NULL DEFAULT '', chat_id INTEGER, thread_id INTEGER, kind TEXT NOT NULL DEFAULT '', is_global INTEGER NOT NULL DEFAULT 0, aliases TEXT NOT NULL DEFAULT '',
  UNIQUE(scope, project, key));
CREATE TABLE chat_invites(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, member_id TEXT NOT NULL, name TEXT NOT NULL,
  invited_by TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL, sent_at INTEGER NOT NULL,
  sends INTEGER NOT NULL DEFAULT 1, decided_at INTEGER, PRIMARY KEY(chat_id, member_id));
CREATE TABLE canvas_items(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL DEFAULT '',
  preview TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL, author TEXT NOT NULL DEFAULT 'me', hidden INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE mem_entries(
  id INTEGER PRIMARY KEY, owner_kind TEXT NOT NULL, owner_id TEXT NOT NULL, layer TEXT NOT NULL, layer_key TEXT NOT NULL,
  home TEXT, text TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT '',
  pinned INTEGER NOT NULL DEFAULT 0, uses INTEGER NOT NULL DEFAULT 0, version INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, valid_until INTEGER, deleted_at INTEGER, superseded_by INTEGER, topic TEXT NOT NULL DEFAULT '', aliases TEXT NOT NULL DEFAULT '', uid TEXT NOT NULL DEFAULT '', origin TEXT NOT NULL DEFAULT '', local_only INTEGER NOT NULL DEFAULT 0, reviewed INTEGER NOT NULL DEFAULT 1);
CREATE TABLE mem_history(
  id INTEGER PRIMARY KEY, entry_id INTEGER NOT NULL, version INTEGER NOT NULL, op TEXT NOT NULL, text TEXT NOT NULL,
  by TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE mem_grants(
  bot TEXT NOT NULL, layer TEXT NOT NULL, layer_key TEXT NOT NULL, granted_by TEXT NOT NULL, granted_at INTEGER NOT NULL,
  PRIMARY KEY(bot, layer, layer_key));
CREATE TABLE mem_homes(kind TEXT NOT NULL, id TEXT NOT NULL, home TEXT, PRIMARY KEY(kind, id));
CREATE TABLE bots(id TEXT PRIMARY KEY, def TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE bot_proposals(
  id INTEGER PRIMARY KEY, bot TEXT NOT NULL, run_id INTEGER NOT NULL, fact_key TEXT NOT NULL, title TEXT NOT NULL,
  detail TEXT NOT NULL, action TEXT NOT NULL, url TEXT, state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL,
  decided_at INTEGER, decided_by TEXT, done_at INTEGER, note TEXT NOT NULL DEFAULT '', UNIQUE(bot, fact_key));
CREATE TABLE bot_actions(proposal_id INTEGER PRIMARY KEY, thread_id INTEGER, started_at INTEGER NOT NULL);
CREATE TABLE tickets(
  id INTEGER PRIMARY KEY, type TEXT NOT NULL, title TEXT NOT NULL, spec TEXT NOT NULL DEFAULT '',
  checks TEXT NOT NULL DEFAULT '[]', role TEXT NOT NULL DEFAULT '', agent TEXT NOT NULL DEFAULT '',
  model TEXT NOT NULL DEFAULT '', status TEXT NOT NULL, links TEXT NOT NULL DEFAULT '[]',
  retries INTEGER NOT NULL DEFAULT 0, cost_usd REAL, parent_id INTEGER REFERENCES tickets(id),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, board_order INTEGER NOT NULL DEFAULT 0, acceptance TEXT NOT NULL DEFAULT '[]', approvals TEXT NOT NULL DEFAULT '{}', factory_id TEXT, priority TEXT, captain TEXT, prompt TEXT, spec_by TEXT);
CREATE TABLE ticket_events(
  id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE, at INTEGER NOT NULL,
  actor TEXT NOT NULL, kind TEXT NOT NULL, from_status TEXT, to_status TEXT NOT NULL,
  retries INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '');
CREATE TABLE memory_history(
  hist_id INTEGER PRIMARY KEY, memory_id INTEGER NOT NULL, op TEXT NOT NULL, at INTEGER NOT NULL, restored_at INTEGER,
  scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL, source_agent TEXT NOT NULL, updated_at INTEGER NOT NULL,
  pinned INTEGER NOT NULL, project TEXT NOT NULL, chat_id INTEGER, thread_id INTEGER, kind TEXT NOT NULL,
  is_global INTEGER NOT NULL, aliases TEXT NOT NULL DEFAULT '');
CREATE TABLE bot_outward(proposal_id INTEGER PRIMARY KEY, plan TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE thread_spend(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cost_micro_usd INTEGER, updated_at INTEGER NOT NULL);
CREATE TABLE mem_temporary(chat INTEGER PRIMARY KEY);
CREATE TABLE mem_recalls(
  thread_id INTEGER NOT NULL, turn_at INTEGER NOT NULL, n INTEGER NOT NULL, uid TEXT NOT NULL, why TEXT NOT NULL,
  PRIMARY KEY(thread_id, turn_at, n));
CREATE TABLE bot_runs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, bot TEXT NOT NULL, occurrence TEXT NOT NULL, status TEXT NOT NULL, checked INTEGER NOT NULL DEFAULT 0,
  remembered INTEGER NOT NULL DEFAULT 0, proposed INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '',
  started_at INTEGER NOT NULL, ended_at INTEGER, UNIQUE(bot, occurrence));
CREATE TABLE thread_seen(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, last_seen_id INTEGER NOT NULL,
  seen_at INTEGER NOT NULL);
CREATE TABLE goals(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, title TEXT NOT NULL,
  steps TEXT NOT NULL DEFAULT '[]', state TEXT NOT NULL DEFAULT 'active', seen_msg INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, due_at INTEGER);
CREATE TABLE turn_queue(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, text TEXT NOT NULL,
  position INTEGER NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE turn_next(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, resume_at INTEGER, agent TEXT, model TEXT,
  updated_at INTEGER NOT NULL);
CREATE TABLE search_docs(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, src TEXT NOT NULL, ref INTEGER NOT NULL, thread_id INTEGER, author TEXT,
  role TEXT, open INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL, body TEXT NOT NULL, place TEXT, at INTEGER NOT NULL,
  UNIQUE(src, ref));
CREATE TABLE notifications(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, captain TEXT, title TEXT NOT NULL,
  thread_id INTEGER REFERENCES threads(id) ON DELETE CASCADE, message_id INTEGER, route TEXT NOT NULL,
  quiet INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0, key TEXT UNIQUE);
CREATE TABLE native_gate_queue(
           sequence INTEGER PRIMARY KEY AUTOINCREMENT,
           ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id),
           worktree TEXT NOT NULL CHECK(length(trim(worktree)) > 0),
           branch TEXT NOT NULL CHECK(length(trim(branch)) > 0));
CREATE TABLE factory_queue(
        id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id) ON DELETE CASCADE,
        worktree TEXT NOT NULL, branch TEXT NOT NULL);
CREATE TABLE factories(
           id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, project_id TEXT NOT NULL,
           name TEXT NOT NULL, ticket_source TEXT NOT NULL DEFAULT '',
           UNIQUE(workspace_id, project_id));
CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, aliases, content='memory', content_rowid='id', tokenize='porter unicode61');
CREATE VIRTUAL TABLE search_fts USING fts5(title, body, content='search_docs', content_rowid='id',
  tokenize='unicode61 remove_diacritics 2', prefix='2 3');
CREATE VIRTUAL TABLE mem_fts USING fts5(topic, text, aliases, content='mem_entries', content_rowid='id', tokenize='porter unicode61');
CREATE INDEX messages_thread ON messages(thread_id, id);
CREATE INDEX gate_runs_project ON gate_runs(project, at DESC);
CREATE INDEX proof_steps_doc ON proof_steps(thread_id, doc);
CREATE INDEX handoffs_to ON handoffs(to_thread, state, id);
CREATE INDEX routine_runs_teammate ON routine_runs(teammate, id DESC);
CREATE INDEX held_approvals_state ON held_approvals(state, id);
CREATE INDEX teammate_memory_mate ON teammate_memory(teammate, scope);
CREATE INDEX run_messages_thread ON run_messages(thread_id, run_id, msg_id);
CREATE INDEX run_artifacts_thread ON run_artifacts(thread_id, run_id, artifact_id);
CREATE INDEX automation_runs_status ON automation_runs(status, lease_until);
CREATE INDEX automation_runs_item ON automation_runs(project, automation_id, id DESC);
CREATE INDEX settle_summaries_thread ON settle_summaries(thread_id, created_at DESC);
CREATE INDEX invite_links_project ON invite_links(project);
CREATE INDEX project_invites_project ON project_invites(project, state);
CREATE INDEX workspace_projects_project ON workspace_projects(project);
CREATE INDEX workspace_repos_repo ON workspace_repos(repo);
CREATE INDEX canvas_items_project ON canvas_items(project, hidden, position);
CREATE INDEX mem_entries_key ON mem_entries(layer_key, layer);
CREATE INDEX mem_entries_owner ON mem_entries(owner_kind, owner_id);
CREATE INDEX mem_history_entry ON mem_history(entry_id, id);
CREATE INDEX tickets_status ON tickets(status, id);
CREATE INDEX ticket_events_ticket ON ticket_events(ticket_id, id);
CREATE INDEX memory_history_note ON memory_history(memory_id, hist_id);
CREATE INDEX goals_thread ON goals(thread_id, id);
CREATE INDEX turn_queue_thread ON turn_queue(thread_id, position);
CREATE INDEX search_docs_thread ON search_docs(thread_id, open);
CREATE INDEX notifications_read ON notifications(read, id);
CREATE INDEX mem_entries_uid ON mem_entries(uid);
CREATE TRIGGER run_messages_thread_guard BEFORE INSERT ON run_messages
WHEN NOT EXISTS(SELECT 1 FROM messages WHERE id=NEW.msg_id AND thread_id=NEW.thread_id)
BEGIN SELECT RAISE(ABORT, 'run message thread mismatch'); END;
CREATE TRIGGER run_artifacts_thread_guard BEFORE INSERT ON run_artifacts
WHEN NOT EXISTS(SELECT 1 FROM artifacts WHERE id=NEW.artifact_id AND thread_id=NEW.thread_id)
BEGIN SELECT RAISE(ABORT, 'run artifact thread mismatch'); END;
CREATE TRIGGER memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO memory_fts(rowid,key,body,aliases) VALUES(new.id,new.key,new.body,new.aliases);
END;
CREATE TRIGGER memory_ad AFTER DELETE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body,aliases) VALUES('delete',old.id,old.key,old.body,old.aliases);
END;
CREATE TRIGGER memory_au AFTER UPDATE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body,aliases) VALUES('delete',old.id,old.key,old.body,old.aliases);
  INSERT INTO memory_fts(rowid,key,body,aliases) VALUES(new.id,new.key,new.body,new.aliases);
END;
CREATE TRIGGER search_docs_ai AFTER INSERT ON search_docs BEGIN
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body); END;
CREATE TRIGGER search_docs_ad AFTER DELETE ON search_docs BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body); END;
CREATE TRIGGER search_docs_au AFTER UPDATE OF title, body ON search_docs BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body); END;
CREATE TRIGGER search_threads_ad AFTER DELETE ON threads BEGIN
  DELETE FROM search_docs WHERE src='message' AND thread_id=old.id; END;
CREATE TRIGGER search_artifacts_ai AFTER INSERT ON artifacts BEGIN
  DELETE FROM search_docs WHERE src='artifact' AND ref IN
    (SELECT id FROM artifacts WHERE thread_id=new.thread_id AND key=new.key AND id<>new.id);
  INSERT INTO search_docs(kind,src,ref,thread_id,title,body,at) VALUES(
    CASE WHEN new.path='' THEN 'doc' ELSE 'file' END, 'artifact', new.id, new.thread_id,
    CASE WHEN new.path='' THEN new.title ELSE replace(replace(new.path,'\','/'), rtrim(replace(new.path,'\','/'), replace(replace(new.path,'\','/'), '/', '')), '') END,
    CASE WHEN new.path='' THEN substr(new.content,1,65536) ELSE new.path END, new.created_at); END;
CREATE TRIGGER search_artifacts_ad AFTER DELETE ON artifacts BEGIN
  DELETE FROM search_docs WHERE src='artifact' AND ref=old.id; END;
CREATE TRIGGER search_canvas_ai AFTER INSERT ON canvas_items WHEN new.hidden=0 BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,place,at) VALUES(CASE WHEN new.kind IN ('file','image') THEN 'file'
    ELSE 'doc' END, 'canvas', new.id, new.title, substr(new.body,1,65536), new.project, new.updated_at); END;
CREATE TRIGGER search_canvas_au AFTER UPDATE ON canvas_items BEGIN
  DELETE FROM search_docs WHERE src='canvas' AND ref=old.id;
  INSERT INTO search_docs(kind,src,ref,title,body,place,at) SELECT CASE WHEN new.kind IN ('file','image') THEN 'file'
    ELSE 'doc' END, 'canvas', new.id, new.title, substr(new.body,1,65536), new.project, new.updated_at
    WHERE new.hidden=0; END;
CREATE TRIGGER search_canvas_ad AFTER DELETE ON canvas_items BEGIN
  DELETE FROM search_docs WHERE src='canvas' AND ref=old.id; END;
CREATE TRIGGER search_tickets_ai AFTER INSERT ON tickets BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,place,at)
    VALUES('ticket','ticket',new.id,new.title,substr(new.spec,1,65536),new.status,new.updated_at); END;
CREATE TRIGGER search_tickets_au AFTER UPDATE OF title, spec, status ON tickets BEGIN
  UPDATE search_docs SET title=new.title, body=substr(new.spec,1,65536), place=new.status, at=new.updated_at
    WHERE src='ticket' AND ref=new.id; END;
CREATE TRIGGER search_tickets_ad AFTER DELETE ON tickets BEGIN
  DELETE FROM search_docs WHERE src='ticket' AND ref=old.id; END;
CREATE TRIGGER search_memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,at)
    VALUES('memory','memory',new.id,new.key,substr(new.body,1,65536),new.updated_at); END;
CREATE TRIGGER search_memory_au AFTER UPDATE OF key, body ON memory BEGIN
  UPDATE search_docs SET title=new.key, body=substr(new.body,1,65536), at=new.updated_at
    WHERE src='memory' AND ref=new.id; END;
CREATE TRIGGER search_memory_ad AFTER DELETE ON memory BEGIN
  DELETE FROM search_docs WHERE src='memory' AND ref=old.id; END;
CREATE TRIGGER mem_fts_ai AFTER INSERT ON mem_entries BEGIN
  INSERT INTO mem_fts(rowid,topic,text,aliases) VALUES(new.id,new.topic,new.text,new.aliases);
END;
CREATE TRIGGER mem_fts_ad AFTER DELETE ON mem_entries BEGIN
  INSERT INTO mem_fts(mem_fts,rowid,topic,text,aliases) VALUES('delete',old.id,old.topic,old.text,old.aliases);
END;
CREATE TRIGGER mem_fts_au AFTER UPDATE OF topic,text,aliases ON mem_entries BEGIN
  INSERT INTO mem_fts(mem_fts,rowid,topic,text,aliases) VALUES('delete',old.id,old.topic,old.text,old.aliases);
  INSERT INTO mem_fts(rowid,topic,text,aliases) VALUES(new.id,new.topic,new.text,new.aliases);
END;
CREATE TRIGGER mem_uid AFTER INSERT ON mem_entries WHEN new.uid='' BEGIN
  UPDATE mem_entries SET uid=lower(hex(randomblob(16))) WHERE id=new.id;
END;
PRAGMA user_version=39;
