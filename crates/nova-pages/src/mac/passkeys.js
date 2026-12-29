// The engine tells every site that passkeys work here, and then refuses each one: a Mac gives them only to a browser that Apple
// has said yes to. So a site hears that there are none, and offers what works. What asks for one stays as it is, for some
// sites break without it.
(() => {
  const its = globalThis.PublicKeyCredential;
  if (!its) return;
  const says = (name, answer) => {
    if (typeof its[name] === "function") its[name] = new Proxy(its[name], { apply: answer });
  };
  says("isUserVerifyingPlatformAuthenticatorAvailable", async () => false);
  says("isConditionalMediationAvailable", async () => false);
  const none = ["conditionalCreate", "conditionalGet", "conditionalMediation", "hybridTransport", "passkeyPlatformAuthenticator",
    "userVerifyingPlatformAuthenticator"];
  says("getClientCapabilities", async (was, who, args) => {
    const all = await Reflect.apply(was, who, args);
    for (const name of none) if (name in all) all[name] = false;
    return all;
  });
})();
