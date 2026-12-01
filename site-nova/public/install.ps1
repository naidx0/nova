# Compat stub (ticket #387): the hosted Cloudflare Pages install/build step and
# site-nova/build.mjs still reach this path after #230 deleted it. It prints the
# real one-line installer (scripts/install.ps1, served with each Nova release on
# naidx0/nova); it does not download.
Write-Host "Install Nova on Windows: irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex"
