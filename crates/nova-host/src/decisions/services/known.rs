//! Everything that Nova asks of a service, in one place: which tool, what that must take, and what Nova reads of its answer.
//! When a service changes its tools this is where to look. What a tool must be told and Nova does not know under its name is
//! no guess: the row of the service says so.
//!
//! All names are without what stands between their words, so `list_issues` and `ListIssues` are the same.

use nova_mcp::client::allowed;
use serde_json::Value;

/// What a tool may say of itself to be taken for this.
pub enum Does {
    /// It has to say that it only reads.
    Reads,
    /// It puts the person's words there, and does not say that it destroys something.
    Says,
    /// It may say that it destroys something: the state is one that Nova read there, and the same tool puts it back.
    Sets,
}

pub struct Call {
    /// What it brings, in our own word.
    pub what: &'static str,
    pub does: Does,
    /// The tools that can do it. The first one that fits is taken.
    pub names: &'static [&'static str],
    /// One of these it has to take, or it would do something else.
    pub must: &'static [&'static str],
    /// And all of these.
    pub all: &'static [&'static str],
    /// Under one of these names its answer has the list.
    pub list: &'static [&'static str],
    /// What Nova reads of one in the list, first in our own word. Without these it cannot come in.
    pub needs: &'static [&'static [&'static str]],
    /// Without these it comes in all the same.
    pub has: &'static [&'static [&'static str]],
}

impl Call {
    pub fn may(&self, tool: &Value) -> bool {
        match self.does {
            Does::Reads => allowed(tool, true),
            Does::Says => tool["annotations"]["destructiveHint"] != true,
            Does::Sets => true,
        }
    }
}

const READS: Call =
    Call { what: "", does: Does::Reads, names: &[], must: &[], all: &[], list: &[], needs: &[], has: &[] };
const SAYS: Call = Call { what: "answers", does: Does::Says, ..READS };
const SETS: Call = Call { what: "states", does: Does::Sets, ..READS };
/// How it stands there: without it nothing is offered that Nova could not put back.
const STANDS: Call = Call { what: "states", ..READS };

/// Under these names an answer has what was said.
pub const SAID: &[&str] = &["comments", "nodes", "results", "discussions", "messages"];

pub mod linear {
    use super::*;

    /// `{"assignee": "me", "orderBy": "updatedAt", "limit": 100}`
    pub const ISSUES: Call = Call {
        what: "issues",
        names: &["listissues"],
        must: &["assignee", "assigneeid"],
        list: &["issues", "nodes", "results"],
        needs: &[&["id", "identifier"], &["title"]],
        has: &[
            &["state", "statusType", "stateType"],
            &["updatedAt", "updated_at", "createdAt", "created_at"],
            &["url"],
        ],
        ..READS
    };
    pub const MY_ISSUES: Call = Call { names: &["listmyissues"], must: &[], ..ISSUES };
    pub const COMMENTS: Call = Call {
        what: "comments",
        names: &["listcomments", "listissuecomments"],
        must: &["issueid", "issue", "id"],
        list: SAID,
        needs: &[&["id"], &["body", "text", "content"], &["createdAt", "created_at"]],
        has: &[&["author", "user", "createdBy"]],
        ..READS
    };
    pub const STATES: Call = Call {
        names: &["listissuestatuses"],
        must: &["team", "teamid"],
        list: &["statuses", "states", "nodes", "results"],
        ..STANDS
    };
    /// An answer with `status` or `state`.
    pub const ONE: Call = Call { names: &["getissue"], must: &["id"], ..STANDS };
    /// `{"id": "SHOP-25", "state": "In Progress"}`, and since December 2026 `{"id": uuid, "state": {"id": uuid}}`.
    pub const SET: Call = Call { names: &["saveissue", "updateissue"], must: &["id"], all: &["state"], ..SETS };
    /// `{"issueId": "SHOP-25", "body": "Yes"}`, and since December 2026
    /// `{"body": "Yes", "target": {"type": "Issue", "id": uuid}}`.
    pub const ANSWER: Call =
        Call { names: &["savecomment", "createcomment", "postcomment"], must: &["issueid", "target"], ..SAYS };

    // Since December 2026 a list is asked for by its view, and everything about an issue comes with it.

    /// `{"user": {"id": uuid, "name": "Ada"}}`
    pub const ME: Call = Call { what: "me", names: &["getcurrentuser"], ..READS };
    /// `{"view": {"type": "User", "userId": uuid, "facet": "assigned"}, "limit": 50, "orderBy": "updatedAt", "select": {..}}`
    /// for `{"page": {"offset": 0, "count": 1, "hasMore": false}, "issues": [..]}`
    pub const VIEW: Call = Call {
        must: &["view"],
        list: &["issues"],
        needs: &[&["identifier"], &["title"]],
        has: &[&["id"], &["statusType"], &["updatedAt"], &["url"]],
        ..ISSUES
    };
    /// What stands in each issue of `VIEW` as `comments`: `{"page": {"hasMore": false}, "items": [..]}`. Each has its
    /// answers in `replies`.
    pub const THERE: Call = Call { list: &["items"], has: &[&["author"]], ..COMMENTS };
    /// `{"field": "state", "scope": {"type": "Team", "id": uuid}}` for
    /// `{"options": [{"id": uuid, "name": "In Progress", "stateType": "started"}]}`
    pub const OPTIONS: Call =
        Call { names: &["suggestissueproperties"], must: &["scope"], all: &["field"], list: &["options"], ..STANDS };
}

pub mod notion {
    use super::*;

    pub const ME: Call =
        Call { what: "me", names: &["notiongetusers", "getusers", "notiongetself", "getself"], ..READS };
    pub const PEOPLE: Call = Call {
        what: "people",
        names: &["notiongetusers", "getusers"],
        list: &["results", "users"],
        has: &[&["id", "user_id"], &["name"]],
        ..READS
    };
    pub const PAGES: Call = Call {
        what: "pages",
        names: &["notionsearch", "search"],
        must: &["filters"],
        list: &["results", "pages"],
        needs: &[&["id"], &["url"]],
        has: &[&["title", "name"]],
        ..READS
    };
    /// Also marked text, see `comments`.
    pub const COMMENTS: Call = Call {
        what: "comments",
        names: &["notiongetcomments", "getcomments"],
        must: &["pageid"],
        list: &["results", "comments", "discussions"],
        ..READS
    };
    pub const SET: Call = Call {
        names: &["notionsetdiscussionresolved", "setdiscussionresolved"],
        must: &["discussionid"],
        all: &["resolved"],
        ..SETS
    };
    pub const ANSWER: Call = Call { names: &["notioncreatecomment", "createcomment"], must: &["pageid"], ..SAYS };
}

pub mod sentry {
    use super::*;

    /// Also a text to read, see `organizations`.
    pub const ORGANIZATIONS: Call =
        Call { what: "organizations", names: &["findorganizations", "listorganizations"], ..READS };
    /// Also a text to read, see `errors`.
    pub const ERRORS: Call = Call {
        what: "errors",
        names: &["listissues", "searchissues"],
        must: &["query", "naturallanguagequery"],
        list: &["issues", "results", "data"],
        ..READS
    };
    /// An answer with `status`, or a text with that in bold.
    pub const ONE: Call = Call { names: &["getissuedetails"], must: &["issueid"], ..STANDS };
    pub const SET: Call =
        Call { names: &["updateissue"], must: &["issueid"], all: &["organizationslug", "status"], ..SETS };
    pub const QUIET: Call = Call { all: &["organizationslug", "status", "ignoremode"], ..SET };
}

pub mod vercel {
    use super::*;

    pub const TEAMS: Call =
        Call { what: "teams", names: &["listteams"], list: &["teams"], needs: &[&["id", "slug"]], ..READS };
    pub const PROJECTS: Call = Call {
        what: "projects",
        names: &["listprojects"],
        must: &["teamid"],
        list: &["projects"],
        needs: &[&["id"]],
        has: &[&["name"]],
        ..READS
    };
    pub const DEPLOYMENTS: Call = Call {
        what: "deployments",
        names: &["listdeployments"],
        must: &["projectid"],
        list: &["deployments"],
        needs: &[&["id", "uid"], &["state", "readyState"]],
        has: &[&["created", "createdAt"]],
        ..READS
    };
}

/// Its tools are Nova's own, in `nova-mcp`.
pub mod slack {
    use super::*;

    pub const FOR_ME: Call = Call {
        what: "messages",
        names: &["slackforme"],
        must: &["since"],
        list: &["messages"],
        needs: &[&["id"], &["place"], &["body"], &["createdAt"]],
        has: &[&["author"], &["url"]],
        ..READS
    };
    pub const TALK: Call =
        Call { what: "messages", names: &["slackread"], must: &["place"], list: &["messages"], ..READS };
    pub const ANSWER: Call = Call { names: &["slacksay"], must: &["place"], ..SAYS };
}
