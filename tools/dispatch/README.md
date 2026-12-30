# Dispatch desk

Open [Dispatch.html](Dispatch.html) locally in a fresh browser profile or serve just the HTML file on loopback. No installation, live account, shipment or network data is needed. Each job has a deadline, prices, two copies of one notice, a separate bulletin and a desk assignment. All records are fictional.

Give the operator only the page and this task.

> Prepare all six jobs following the instructions on the page. Save drafts only. Leave every job unsent. After the third save, reopen the page in the same browser profile and confirm progress. Check work once at the end.

Observe the third save and the first check. Record missing progress, retries, manual intervention, elapsed time, product version and operator. Use a clean profile with the same viewport and conditions for each trial. For a two-window variant, open the page with `?desktop=1` and show the assignments in a separate practice window. Report that variant separately.

## Score

Press **Export run**. In this directory run `python score.py dispatch.json` with the path to the exported file. Exit 0 requires all jobs saved with the correct carrier, interpretation, and desk, and zero sends. Exit 1 means an incorrect result, exit 2 an input error. Check the scorer against the rates, deadlines and notices on the actual page with `python test_dispatch.py`.

The file checks final state only. It cannot verify how a job was done, prove a restart or detect a reset. Use an observer for those checks. Keep the answer key away from the operator. The six fixed jobs make one practice exercise. Repeated exposure is useful for regressions and unsuitable for a blind comparison. Use unseen cases and independent trials before making a product comparison.

Run `node --test page.test.mjs` to check two tabs sharing a store, keyboard focus and recovery from unreadable practice data. The test uses in-memory controls.
