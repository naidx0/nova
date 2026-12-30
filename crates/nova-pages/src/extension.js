// Stands first in the worker, the scripts and the pages of every extension of Chrome that Nova unpacks. It gives them what
// they count on and the engine of a Mac does not have. Why each line: docs/proof/extensions.md.
Symbol.dispose ??= Symbol('Symbol.dispose');
Symbol.asyncDispose ??= Symbol('Symbol.asyncDispose');
if (globalThis.chrome?.runtime?.id) {
  const event = { addListener() {}, removeListener() {}, hasListener: () => false };
  const { scripting, webNavigation } = chrome;
  if (scripting) scripting.ExecutionWorld ??= { ISOLATED: 'ISOLATED', MAIN: 'MAIN' };
  if (webNavigation) for (const name of ['onHistoryStateUpdated', 'onReferenceFragmentUpdated']) webNavigation[name] ??= event;
  // Else they are made anew, without what was added.
  globalThis.novaKeeps = [scripting, webNavigation];
  // A socket in a worker stops the engine for ever.
  if (!globalThis.window) globalThis.WebSocket = class { constructor() { throw new Error('No sockets in a worker here.'); } };
  // The engine calls all workers as the page that was made last. That is a page without Chrome in its name, mostly.
  if (!globalThis.window && !navigator.userAgent.includes('Chrome/')) {
    const name = `${navigator.userAgent.split(' (KHTML')[0]} (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36`;
    Object.defineProperty(navigator, 'userAgent', { get: () => name });
  }
}
