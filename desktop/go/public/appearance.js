// Parser blocking, so the first paint is already in the system's theme.
{
  const dark = matchMedia("(prefers-color-scheme: dark)");
  const paint = () => (document.documentElement.dataset.theme = dark.matches ? "dark" : "light");
  paint();
  dark.addEventListener("change", paint);
}
