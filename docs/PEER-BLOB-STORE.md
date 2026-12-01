# Peer blob storage

Each app peer machine opens one content-addressed store at `<peer data directory>/blobs`. Every hosted and joined chat
uses that same directory, which has a 1 GiB payload quota and a 512-entry metadata cap. When either cap is exceeded,
the oldest completed blobs are evicted first. Files are keyed by their SHA-256 hash; metadata and payload bytes remain
outside the signed chat/session snapshots. Host artifact metadata is rebuilt from the verified host log, and member
artifact metadata remains in the member snapshot.

On Unix, the store holds an exclusive directory lock, uses descriptor-relative no-follow filesystem operations, checks
whole-file and per-chunk hashes when accepting data and after restart, and verifies each chunk before serving or saving
it. Startup recounts actual file sizes and removes verified corrupt, missing-sidecar, orphan, and temporary entries;
cleanup or inconclusive I/O errors abort store startup rather than silently reducing the quota count. Platforms without
the required safe directory operations continue with the existing in-memory session behavior and report that persistent
peer blobs are unavailable.

Completed artifacts are persisted and can be saved again after restart. A host can serve its own artifacts again from
its verified disk copy; a member's cached artifact is not promoted to chat authority from announcement metadata alone.
After a host restart, the member's restored announcement stays unverified until the member reconnects: the host then
pulls that file from the member again and checks every chunk and the whole hash before it serves it in that chat.
Incoming transfer assemblers and outgoing transfer retry state are still transient: restarting during a transfer does
not resume it. Incomplete incoming transfers share one machine-wide reservation (64 MiB, 256 transfers) and expire after
30 minutes. Files a member stages in memory for its host (a chat without the disk store) share one machine-wide outbound
budget of 128 MiB. A transfer can be ended by either side with a `blob_cancel` frame: the member withdraws a share
(`cancel_share`), or the host gives up on an expired or unanswered pull (or `cancel_upload`); the other side stops and
frees what it held. A member drops its staged chunks when the host cancels; a file kept on disk stays offered.
Persistent partial-transfer resume remains open work.

Hosts keep at most 512 per-chat artifact authorization records, newest first. Requests are served only for artifacts
announced in that chat and visible under the member's history access and join position. Members serve only a source
they shared in the current session or whose signed artifact announcement remains in their authenticated outbox after
restart; machine-wide cache membership by itself grants no access. Remote member announcements restored from the host
log remain unverified until the source reuploads bytes, so a cached hash from another chat cannot be disclosed.
