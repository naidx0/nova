// Parser blocking, before the stylesheet or any visible content.
performance.mark("nova:script");
{
  const root = document.documentElement;
  const { theme } = JSON.parse(localStorage.getItem("appearance") || "{}");
  root.dataset.theme = theme === "dark" || theme === "light" ? theme :
    matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  const platform = window.nova.platform;
  root.dataset.platform = platform === "darwin" ? "macos" : platform === "win32" ? "windows" : platform;
}
