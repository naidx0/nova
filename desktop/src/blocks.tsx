// An artifact an agent published as blocks (`{title, source, blocks: [{kind, data}]}`): its title, where it came
// from, and each block drawn as itself. A kind this view does not know folds its own data away; the document is never
// shown as JSON text.
import { useContext, useEffect, useState } from "react";
import { call, type Data } from "./api";
import { Host, Message } from "./message";
import { useHostPicture } from "./turn_files";
import { Artifact, Globe } from "./icons";

export type Block = { kind: string; data: Data };
export type BlockDoc = { title?: string; source?: string; blocks: Block[]; truncated?: boolean };
// Published JSON can name blocks without going through the harness's page validator.
const PAGE_MAX_BLOCKS = 50;
const AUTO_IMAGES = 8;
const text = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");
const record = (v: unknown): v is Data => !!v && typeof v === "object" && !Array.isArray(v);
const items = (data: Data): Data[] => Array.isArray(data.items) ? data.items.filter(record) : [];

export function blockPage(content?: string): BlockDoc | undefined {
  if (!content || !/^\s*\{/.test(content)) return;
  let doc: Data;
  try {
    doc = JSON.parse(content);
  } catch {
    return;
  }
  if (!Array.isArray(doc.blocks)) return;
  const blocks: Block[] = [];
  for (const b of doc.blocks.slice(0, PAGE_MAX_BLOCKS)) {
    if (record(b) && typeof b.kind === "string") blocks.push({ kind: b.kind, data: record(b.data) ? b.data : {} });
  }
  if (!blocks.length) return;
  return {
    title: text(doc.title) || undefined,
    source: text(doc.source) || undefined,
    blocks,
    truncated: doc.blocks.length > PAGE_MAX_BLOCKS,
  };
}

// Mount the picture (and start its file read) only after a click.
function DeferredImage({ label, children }: { label: string; children: React.ReactNode }) {
  const [load, setLoad] = useState(false);
  return load ? children : (
    <button type="button" className="blockLink" onClick={() => setLoad(true)}>
      <Artifact />
      <span><b>Load image</b><small className="truncate">{label}</small></span>
    </button>
  );
}

// A picture from the chat's folder comes through the engine, which reads only files inside the project; a data: picture
// draws as it is. One that cannot load says so in its place.
// A page from a thread another computer runs (`thread`) shows its picture from that computer, whatever thread the
// window has open now; whether that computer is reachable is known only while its thread is the open one.
function Picture({ path, caption, project, thread }: { path: string; caption: string; project?: string; thread?: string }) {
  const inline = /^data:image\/[\w.+-]+;base64,/i.test(path) ? path : "";
  const open = useContext(Host);
  const host = thread ? { thread, online: open?.thread === thread ? open.online : true } : null;
  const there = useHostPicture(inline ? null : host, path);
  const [own, set] = useState(inline);
  const [failed, fail] = useState(!path);
  const src = host && !inline ? there.src : own;
  useEffect(() => {
    if (inline || !path || thread) return;
    let live = true;
    call<{ mime: string; data: string }>("file_image", { path, project: project ?? null }).then(
      (r) => live && set("data:" + r.mime + ";base64," + r.data),
      () => live && fail(true),
    );
    return () => {
      live = false;
    };
  }, [path, project, inline, thread]);
  const name = path.startsWith("data:") ? "Image" : path.split(/[\\/]/).at(-1) || "Image";
  return (
    <figure className="blockImage">
      {src && !failed ? (
        <img src={src} alt={caption || name} onError={() => fail(true)} />
      ) : (
        <div className="blockMissing" role={failed || there.error ? "status" : undefined}>
          <Artifact />
          {host && there.error && !inline ? there.error : failed ? "Couldn’t open " + name : "Loading image"}
        </div>
      )}
      {caption && <figcaption>{caption}</figcaption>}
    </figure>
  );
}

function Links({ items }: { items: Data[] }) {
  return (
    <div className="blockLinks">
      {items.map((item, i) => {
        const href = text(item.href);
        const label = text(item.label) || href;
        const web = /^https?:\/\//i.test(href);
        const host = web ? URL.parse(href)?.host : href;
        if (!host) return null;
        const body = (
          <>
            <Globe />
            <span className="truncate">
              <b className="truncate">{label}</b>
              <small className="truncate">{text(item.note) || host}</small>
            </span>
          </>
        );
        return web ? (
          <button key={i} type="button" className="blockLink" title={href} onClick={() => window.nova.openExternal(href)}>
            {body}
          </button>
        ) : (
          <div key={i} className="blockLink" title={href}>
            {body}
          </div>
        );
      })}
    </div>
  );
}

// Pairs from `items: [{k, v}]` (stats, kv) or a plain object of names to values.
function pairs(data: Data): [string, string][] {
  if (Array.isArray(data.items))
    return items(data).map((i) => [text(i.k ?? i.key ?? i.label), text(i.v ?? i.value)]);
  return Object.entries(data).map(([k, v]) => [k, text(v)]);
}

function Table({ cols, rows }: { cols: unknown[]; rows: unknown[] }) {
  return (
    <div className="blockTable">
      <table>
        <thead>
          <tr>{cols.map((c, i) => <th key={i}>{text(c)}</th>)}</tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>{(Array.isArray(r) ? r : []).map((c, j) => <td key={j}>{text(c)}</td>)}</tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Draw({ block: { kind, data }, project, thread }: { block: Block; project?: string; thread?: string }) {
  switch (kind) {
    case "heading": {
      const level = data.level === 1 ? 1 : data.level === 3 ? 3 : 2;
      const H = (["h2", "h2", "h3"] as const)[level - 1];
      return <H className={"blockHeading" + (level === 1 ? " top" : "")}>{text(data.text)}</H>;
    }
    case "text":
    case "markdown":
      return <Message user={false} inline text={text(data.text)} />;
    case "code":
      return <pre className="blockCode"><code>{text(data.text)}</code></pre>;
    case "quote":
      return (
        <blockquote className="blockQuote">
          {text(data.text)}
          {data.by && <cite>{text(data.by)}</cite>}
        </blockquote>
      );
    case "divider":
      return <div className="blockRule" role="separator" />;
    case "image":
      return <Picture path={text(data.path ?? data.src)} caption={text(data.caption)} project={project} thread={thread} />;
    case "links":
    case "sources":
      return <Links items={items(data)} />;
    case "stats":
    case "kv":
      return (
        <dl className="blockPairs">
          {pairs(data).map(([k, v], i) => <div key={i}><dt>{k}</dt><dd>{v}</dd></div>)}
        </dl>
      );
    case "table":
    case "rows":
      return Array.isArray(data.cols) && Array.isArray(data.rows) ? <Table cols={data.cols} rows={data.rows} /> : null;
    case "checklist":
      return (
        <ul className="blockChecks">
          {items(data).map((i, n) => (
            <li key={n} data-state={text(i.state)}>{text(i.label)}</li>
          ))}
        </ul>
      );
    case "file":
    case "video":
    case "pdf":
      return (
        <div className="blockFile">
          <Artifact />
          <span className="truncate">{text(data.caption) || text(data.path)}</span>
        </div>
      );
  }
  return (
    <details className="blockOther">
      <summary>{kind}</summary>
      <pre>{JSON.stringify(data, null, 2)}</pre>
    </details>
  );
}

// `thread`: the thread of another computer the page came from, so its pictures come from there.
export function BlockView({ page, project, thread }: { page: BlockDoc; project?: string; thread?: string }) {
  let images = 0;
  return (
    <div className="blockPage">
      {(page.title || page.source) && (
        <div className="blockHead">
          {page.title && <h1>{page.title}</h1>}
          {page.source && <small className="truncate">{page.source}</small>}
        </div>
      )}
      {page.truncated && <small role="status">Only the first {PAGE_MAX_BLOCKS} blocks are shown.</small>}
      {page.blocks.map((b, i) => {
        const block = <Draw key={i} block={b} project={project} thread={thread} />;
        if (b.kind !== "image" || ++images <= AUTO_IMAGES) return block;
        return <DeferredImage key={i} label={text(b.data.caption) || "Image " + images}>{block}</DeferredImage>;
      })}
    </div>
  );
}
