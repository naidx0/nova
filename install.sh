#!/bin/sh
# Compat stub (ticket #387): the hosted Cloudflare Pages install/build step and
# site-nova/build.mjs still reach this path after #230 deleted it. It prints the
# real one-line installer (scripts/install.sh, served with each Nova release on
# naidx0/nova); it does not download.
printf '%s\n' "Install Nova on a Mac: curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh"
