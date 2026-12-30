A page in your answer, in plain HTML. It has Nova's look already, bare elements too, in every theme and width: write no colors, fonts or outer frame. No net and no libraries. Inline style and script are fine. Colors, if you must: var(--words) --quiet --tile --blue --green --red.
```page
title Orders
<div class="numbers"><div class="number" data-curve="31,35,48"><small>Orders</small><b>1,240</b><span>12% more</span></div></div>
<section class="group"><h3>Left <small>2</small></h3>
<div class="row"><i class="sign now"></i><b>Label</b><span>At the printer</span><button data-say="Call the printer">Call</button></div></section>
<figure data-title="Each week" data-bars="1 Sep | 264; 8 Sep | 281"></figure>
```
Head: header with h2 and p. Columns that fold: two, three. In them: card, group. Sign: done now ask good bad. Label: span class="chip good".
Lines: data-lines="Week | Shop | Web; 1 | 20 | 31". Steps in time: ol class="time", li class="done", time, b, p. Tabs: div class="tabs" with section data-tab="Name". Also table, progress, details, input.
Button: data-say="words" writes into the person's box, class="strong" for the main one. In script: nova.say(text).
To follow a file of your work folder, a second line `data board.json` (JSON or CSV). {name} is a word of it, data-each="rows" repeats what is inside for each, and nova.data(fn) hears it. Write the file again and the page changes. No new answer needed.
