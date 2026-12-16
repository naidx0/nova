// Keep the invitation in memory until the main frame has subscribed, including during cold launch.
const valid = (arg) => /^sequence:\/\/join\/[0-9a-z]{4}(?:-?[0-9a-z]{4}){3}\/?$/i.test(arg);
exports.inbox = (argv, wake) => {
  let pending = argv.find(valid);
  return {
    open(url) {
      if (!valid(url)) return;
      pending = url;
      wake();
    },
    take() {
      const url = pending;
      pending = undefined;
      return url;
    },
  };
};
