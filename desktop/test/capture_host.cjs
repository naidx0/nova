// Keep local applications out of screenshots. Only enumeration is allowed during capture.
const preview = require("../preview.cjs");
const { handlerPolicy } = require("../output.cjs");
const { outputAction } = preview;
preview.outputAction = (ref, action, id, request, os) => {
  if (action !== "apps") throw Error("No system handoff during capture");
  return outputAction(ref, action, id, request, {
    roots: os.roots,
    policy: (excluded) => handlerPolicy("darwin", excluded, "/home", (path) => path),
    apps: async () => [
      { name: "Grid", id: "/Applications/Grid.app" },
      { name: "Grid", id: "/Applications/Tools/Grid.app" },
      { name: "Text Editor", id: "/Applications/Text Editor.app" },
    ],
  });
};
require("../main.cjs");
