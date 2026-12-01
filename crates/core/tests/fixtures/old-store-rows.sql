-- Rows an older build could have written: three pilots (one with a saved mark), a thread, a ticket, a group chat,
-- a project member, a layered memory note with its history, and a chat note. Neutral data; every column named exists
-- in every schema under old-stores/.
INSERT INTO teammates(id,profile,created_at,updated_at) VALUES
 ('ada','{"id":"ada","name":"Ada","role":"","color":"#E93D82","head":"circle","agent":"claude","model":"haiku","effort":null,"routing":null,"routine":null,"created_at":1}',1,1),
 ('bo','{"id":"bo","name":"Bo","role":"","color":"#6260E8","head":"diamond","agent":"codex","model":"gpt-5","effort":null,"routing":null,"routine":null,"created_at":2}',2,2),
 ('cy','{"id":"cy","name":"Cy","role":"","color":"#0A84FF","head":"square","agent":"claude","model":null,"effort":null,"routing":null,"routine":null,"created_at":3,"mark":{"family":"diamond","lines":4,"angle":45,"seed":7}}',3,3);
INSERT INTO threads(id,title,agent,status,created_at,updated_at) VALUES(1,'Launch notes','claude','done',1,1);
INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(1,'user','text','Draft the notes',1),(1,'agent','text','Done.',2);
INSERT INTO tickets(id,type,title,status,created_at,updated_at) VALUES(1,'backend','Tidy the board','queued',1,1);
INSERT INTO projects(id,name,path,created_at) VALUES('p1','Site','C:/work/site',1);
INSERT INTO chats(id,title,created_at) VALUES('c1','Launch',1);
INSERT INTO chat_members(chat_id,id,kind,name,agent,added_at) VALUES('c1','me','person','Me',NULL,1),('c1','mate:ada','agent','Ada','tm:ada',1);
INSERT INTO project_members(project,member_id,name,role,joined_at) VALUES('p1','me','Me','owner',1);
INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,text,created_at,updated_at) VALUES('person','me','person','me','Prefers short replies',1,1);
INSERT INTO mem_history(entry_id,version,op,text,by,at) VALUES(1,1,'create','Prefers short replies','me',1);
INSERT INTO memory(scope,key,body,source_agent,updated_at) VALUES('global','tone','Short.','claude',1);
