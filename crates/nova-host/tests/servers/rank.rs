//! No calls to the public services. The engine reads their vocabulary from local programs.
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

#[tokio::test]
async fn forty_questions_about_public_tools() {
    let rows: Vec<(String, String, String, Vec<String>)> =
        serde_json::from_str(include_str!("public-tools.json")).unwrap();
    let mut groups = BTreeMap::<_, Vec<Value>>::new();
    for (server, name, description, fields) in rows {
        let props: Value = fields.into_iter().map(|name| (name, json!({"type":"string"}))).collect();
        groups.entry(server).or_default().push(json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props}}));
    }
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let mut stores = vec![];
    for (server, list) in &groups {
        let shop = Shop::new();
        shop.behave("only-listed");
        fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(list).unwrap()).unwrap();
        let id = added(&mut w, at, &shop.config(server)).await;
        assert_eq!(w.servers[&id].tools.len(), list.len());
        stores.push(shop);
    }
    let thread = w.thread().await;
    let (mut first, mut found) = (0, 0);
    for [server, name, words] in QUESTIONS {
        assert!(groups[server].iter().any(|t| t["name"] == name));
        let list = super::search::find(&mut w, thread, words).await;
        assert!(list.len() <= 5);
        let rank = list.iter().position(|tool| tool["server"] == server && tool["name"] == name);
        if rank != Some(0) {
            let choices = list.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>();
            println!("{name} rank {:?} from {choices:?}", rank.map(|r| r + 1));
        }
        first += usize::from(rank == Some(0));
        found += usize::from(rank.is_some());
    }
    println!(
        "{} tools, {} questions, {first} first, {found} among five",
        groups.values().map(Vec::len).sum::<usize>(),
        QUESTIONS.len()
    );
    assert!(stores.iter().all(|shop| shop.times("call ") == 0));
    assert_eq!(found, QUESTIONS.len());
    assert_eq!(first, QUESTIONS.len());
}

const QUESTIONS: [[&str; 3]; 40] = [
    ["deepwiki", "ask_wiki_question", "Ask DeepWiki how a repository's code works"],
    ["deepwiki", "read_wiki_contents", "Read the DeepWiki contents for a repository"],
    ["deepwiki", "read_wiki_structure", "List wiki topics before reading the code"],
    ["context7", "resolve-library-id", "Resolve a library name to its Context7 ID"],
    ["context7", "query-docs", "Query Context7 docs for one library version"],
    ["huggingface", "hf_whoami", "Which account is active on Hugging Face?"],
    ["huggingface", "hub_repo_details", "Look up dataset license and downloads on Hugging Face"],
    ["huggingface", "hf_fs", "Find trending models and papers on the Hub"],
    ["github", "get_file_contents", "Read contents of a file in this repo"],
    ["github", "get_file_blame", "File blame for a line"],
    ["github", "get_repository_tree", "Show the repository tree"],
    ["github", "list_commits", "List recent commits on the branch"],
    ["github", "get_commit", "Get details of a commit by SHA"],
    ["github", "create_branch", "Create a new branch from main"],
    ["github", "list_branches", "List branches in this repository"],
    ["github", "fork_repository", "Fork the repository into my account"],
    ["github", "list_repository_collaborators", "Who are the repository collaborators?"],
    ["github", "search_code", "Search code for a symbol"],
    ["github", "search_issues", "Search open issues matching a phrase"],
    ["github", "issue_read", "Get details of a single issue"],
    ["github", "add_issue_comment", "Add a comment to an issue"],
    ["github", "update_issue_comment", "Update my earlier issue comment"],
    ["github", "list_issue_types", "List available issue types"],
    ["github", "list_label", "List labels for this repository"],
    ["github", "create_pull_request", "Open a new pull request"],
    ["github", "list_pull_requests", "List open pull requests"],
    ["github", "merge_pull_request", "Merge this pull request"],
    ["github", "add_reply_to_pull_request_comment", "Reply to a pull request comment"],
    ["github", "update_pull_request_branch", "Update a pull request branch"],
    ["github", "get_latest_release", "What is the latest release?"],
    ["github", "get_release_by_tag", "Find a release by tag"],
    ["github", "list_tags", "List tags for the repository"],
    ["github", "get_job_logs", "Read job logs for a failed workflow"],
    ["github", "actions_run_trigger", "Trigger a workflow run"],
    ["github", "get_discussion_comments", "Get comments on a discussion"],
    ["github", "list_discussion_categories", "Which discussion categories are available?"],
    ["github", "mark_all_notifications_read", "Mark all my notifications as read"],
    ["github", "get_gist", "Get the contents of a gist"],
    ["github", "list_starred_repositories", "List repositories I starred"],
    ["github", "get_team_members", "Who are the members of the team?"],
];
