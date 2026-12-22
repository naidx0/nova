// go/dist is built by scripts/remote-web.mjs and never committed: its shape, so the page typechecks without it.
declare module "*/dist/seq_remote.js" {
  export default function init(): Promise<unknown>;
  export function device_key(): string;
  export function read_code(code: string): string;
  export class Remote {
    static connect(key: string, host: string, relay: string | undefined, name: string, secret?: string): Promise<Remote>;
    readonly welcome: string;
    readonly digits?: string;
    finish(): Promise<string>;
    send(text: string): Promise<void>;
    next(): Promise<string | undefined>;
    close(): Promise<void>;
  }
}
