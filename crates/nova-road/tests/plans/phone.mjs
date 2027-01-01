import {draw} from "./draw.mjs"
import {lower} from "./kit.mjs"
import {entry} from "./list.mjs"
import {fit} from "./talk.mjs"
const q = new URLSearchParams(location.search)
const act = kind => ({[kind]:{thing:"a"}})
const line = (text, acts = [], thread = null) => ({text, thread, acts})
const step = (state, words, lines = [], done_when = "") => ({id:words, state, words, done_when, lines})
const before = {line:"Open the shop on Sundays too", heard:"Open the shop on Sundays too, a plan of 4 steps", marks:["","","",""],
  title:"Open the shop on Sundays too", why:"People ask for it every week, and the bakery next door is open as well.",
  steps:[step("", "Change the hours in the shop's own files", [line("A helper in hours, begins at once")]),
         step("", "Show Sunday on the page", [line("A helper in page, at the same time")]),
         step("", "Tell everybody who works here", [], "The letter is written and nobody has got it yet"),
         step("", "Look at all of it once more")],
  foot:line("2 steps begin at once", [["Start", act("start")]])}
const goes = {line:"Show Sunday on the page", heard:"", marks:["done","at work","","needs you","stopped",""],
  title:before.title, why:before.why,
  steps:[step("done", "Change the hours in the shop's own files", [line("Open from 11 to 16 on Sundays, in three files.", [], "b")]),
         step("at work", "The page shows Sunday, and the bakery", [line("Reading opening-hours.html", [], "c"),
            line("Works by the old words: Show Sunday on the page", [["Tell it", act("tell")], ["Do it again", act("again")]])]),
         step("proposed", "Look whether the bus comes on Sundays", [line("Proposed", [["Take it", act("wish")], ["Leave it", act("wish")]])]),
         step("needs you", "Find out when we close", [line("At four or at five?", [], "d")]),
         step("stopped", "Ask the tax office", [line("The table of taxes is locked.", [["Again", act("again")]], "e"), line("Once before: Nobody answered.")]),
         step("", "Tell everybody who works here", [line("Proposed: Tell everybody who has asked, by letter", [["Take it", act("wish")], ["Leave it", act("wish")]]), line("After “Find out when we close” and “Ask the tax office”")], "The letter is written")],
  foot:line("1 of 5 done", [["Stop", act("stop")]])}
const unkind = {...goes, line:"Sonntagsöffnungszeiten für alle Filialen einschließlich der Lebensmittelabteilung", title:"Sonntagsöffnungszeiten für alle Filialen einschließlich der Lebensmittelabteilungsverwaltung",
  marks:["done","done","done","done","done","at work","at work","needs you","","","",""],
  why:"See https://shop.example.com/admin/opening-hours/weekend-and-holidays/2026/sunday?view=calendar&staff=all",
  steps:[step("done","A",[line("Ok")]), ...goes.steps, ...goes.steps.map(s => ({...s, id:s.id + 2}))], foot:line("12 of 31 done", [["Stop", act("stop")], ["Start", act("start")]])}
const own = {line:"Read the hours", heard:"", marks:["done","at work",""], title:"The agent's list", why:"", steps:[step("done","Find the files"),step("at work","Read the hours"),step("","Change them")], foot:line("1 of 3 done", [["Make it a plan", act("take")]])}
const talk = [{id:"1", by:"you", text:"We want to open on Sundays too. Make a plan first."}, {id:"2", html:["<p>Here is a plan of four steps. Change what you like and press Start.</p>"]}]
const view = {computer:"Workshop", status:"", owner:true, model:["Fine","High"], routines:[], reach:q.get("reach") || "Here", current:"a", running:q.get("plan") === "goes", older:false, memory:[48000,200000],
  inbox:{count:[1, 0, 0, 0]}, threads:[{id:"a",name:"Open the shop on Sundays too",group:"Open",state:"idle",new:false,line:"",then:Date.now(),project:"Shop"}],
  rows:talk, draft:"", also:null, away:q.has("away") ? {back:"a", is:"Settled", says:q.has("again") ? "" : q.get("away") || "A new message brings it back", again:q.has("again") && "Start it again"} :
    q.has("again") ? {back:null, is:"Set aside", says:"", again:"Start it again"} : null, plan:{before, goes, unkind, own}[q.get("plan")]}
const el = id => document.getElementById(id)
el("pair").hidden = true
document.querySelector("main").hidden = false
el("rows").append(el("writer"))
el("draft").disabled = false
const sent = [], went = []
if (q.has("gone")) {
    const helper = (name, n, says) => ({thread:"h" + n, name, agent:["claude", "codex"][n % 2], role:"", part:"", gone:true, state:"waits", says, since:Date.now() - 9 * 60_000, took:null, call:null, turn:null, next:[], stopping:false})
    const row = (id, name, line, ago, state = "idle") => ({id, name, line, state, group:"Open", new:false, stands:state === "idle" ? "Away" : "Needs you", then:Date.now() - ago * 60_000, seen:Date.now() - 320_000, far:"Studio", made:"studio"})
    Object.assign(view, {left:[{default:true, open:true}, {thread:"c"}, {thread:"a"}, {thread:"b"}], others:[], settled:[], reach:"Away", which:{nick:"Studio", made:"studio", seen:Date.now() - 320_000}, computer:"Mac Studio",
        helping:{says:"2 at work", broke:null, halted:null, failed:false, done:false, asks:false, since:null, all:[helper("Check the addresses", 1, "Studio is away"), helper("Write the letter", 2, "Studio is away")]},
        threads:[{...view.threads[0], ...row("a", "Open the shop on Sundays too", "Shop", 40)}, row("b", "Labels for the honey jars", "Shop", 190), row("c", "Which of the two suppliers sends on Fridays", "Office", 25, "asks")]})
}
const show = () => draw(view, q.has("list") ? "list" : "rows", it => went.push(it), (action, extra) => sent.push([action, extra.act || extra]))
show()
fit()
if (q.has("open")) el("doing").click()
if (q.has("crew")) [...document.querySelectorAll("button")].find(it => it.textContent.includes("2 at work")).click()
if (q.has("end")) el("plan").scrollTop = 1e6

// What a finger, a keyboard and a new word from the computer do to it.
if (q.has("check")) {
    const said = []
    const is = (what, so) => said.push((so ? "YES " : "NO  ") + what)
    const press = (name, at = document) => [...at.querySelectorAll("button")].find(it => it.textContent === name)
    view.rows = Array.from({length:60}, (_, i) => ({id:"l" + i, html:["<p>Line " + i + "</p>"]}))
    show()
    const history = el("history")
    is("the line says how far it is", el("doing").textContent === goes.line + "1 of 6" && !el("plan").offsetHeight)
    history.scrollTop = 300
    el("doing").click()
    is("a press shows the steps in place of the talk", el("plan").offsetHeight > 200 && !history.offsetHeight && el("doing").ariaExpanded === "true")
    is("each of them, with what one can do", el("plan").querySelectorAll("li").length === 6 && !!press("Again"))
    const small = [...document.querySelectorAll("#plan button, #foot button, #doing")].filter(it => it.offsetHeight < 44 || it.offsetWidth < 44)
    is("nothing to press is smaller than 44" + small.map(it => ", " + [it.textContent, it.offsetWidth, it.offsetHeight].join(" ")).join(""), !small.length)
    is("nothing runs out at the side", [...document.querySelectorAll("#plan *, footer *")].every(it => it.getBoundingClientRect().right <= innerWidth))
    const again = press("Again"), stop = press("Stop")
    again.focus()
    // The step above goes on in the very moment of the press.
    view.plan = structuredClone(goes)
    view.plan.steps[1].lines[0].text = "Writing opening-hours.html"
    show()
    is("new words of one step leave the others where they are", again.isConnected && stop.isConnected && document.activeElement === again)
    again.click()
    is("a press sends what it was offered, once", JSON.stringify(sent.filter(it => it[0] === "plan")) === JSON.stringify([["plan", act("again")]]))
    view.plan = structuredClone(view.plan)
    view.plan.steps[4] = step("at work", "Ask the tax office")
    show()
    is("the keys stay on the page when their button goes", document.activeElement === el("plan"))
    press("At four or at five?").click()
    is("what a helper says leads to its thread", went.join() === "d")
    el("plan").scrollTop = 20
    view.plan = structuredClone(view.plan)
    view.plan.steps[0].lines[0].text += " It took a while."
    show()
    is("nothing jumps while one reads" + (el("plan").scrollTop === 20 ? "" : ", " + el("plan").scrollTop), el("plan").scrollTop === 20)
    view.reach = "Away"
    show()
    is("away, nothing can be pressed but one can read", [...document.querySelectorAll("#plan .acts button, #foot button")].every(it => it.disabled) && el("plan").textContent.includes("Tell everybody"))
    view.reach = "Here"
    el("doing").click()
    is("and back in the talk one is where one was", !el("plan").offsetHeight && Math.abs(history.scrollTop - 300) < 2)
    el("doing").click()
    view.current = "b"
    view.plan = null
    show()
    is("another thread shows its talk", !el("plan").offsetHeight && !el("doing").offsetHeight && history.offsetHeight > 200)
    is("one that is not settled says nothing", !el("away").offsetHeight)
    const seen = Date.now() - 5 * 60_000 - 20_000
    view.which = {nick:"Studio", made:"studio", seen}
    view.reach = "Away"
    show()
    const gone = document.querySelector("#notice .gone")
    is("a computer that is away is its sign, dimmed, with its short name", gone?.textContent === "Studio" && gone.querySelector(".computer-is.studio") && getComputedStyle(gone.querySelector(".computer-is")).opacity === "0.5" && getComputedStyle(gone.querySelector(".gone-is"), "::after").maskImage.includes("away.svg"))
    view.helping = {says:"1 at work", all:[{thread:"c", name:"Write the letter", agent:"codex", state:"waits", gone:true, says:"Studio is away", next:[]}]}
    show()
    ;[...document.querySelectorAll("button")].find(it => it.textContent.includes("1 at work")).click()
    is("who helps there has the same sign and no sentence", document.querySelector(".helper .gone")?.textContent === "Studio" && !document.querySelector(".helper").textContent.includes("is away"))
    lower()
    view.helping = null
    const row = entry({id:"b", name:"Labels", state:"idle", line:"Away", stands:"Away", seen, then:seen, far:"Studio", made:"studio"}, () => {}, view.which)
    is("so has a session in the list, whose end says a time again", row.querySelector(".far .gone")?.textContent === "Studio" && !row.textContent.includes("Away"))
    is("and one hears since when", gone?.ariaLabel === "Studio is away, last seen 5 min ago")
    is("beside it stands what that means", el("notice").textContent === "StudioWhat you write goes out when it is back.")
    view.owner = false
    show()
    is("a guest has no such sign of somebody else's computer", !document.querySelector("#notice .gone"))
    view.owner = true
    view.trouble = "This phone is offline."
    show()
    is("where the phone itself is the reason, that is said", el("notice").textContent === "This phone is offline. What you write goes out when it is back.")
    delete view.trouble
    view.reach = "Here"
    show()
    is("and nothing of it stays", !el("notice").textContent)
    view.away = {back:"boss", is:"Settled", says:"With Opening hours for all shops, also those abroad"}
    show()
    const back = press("Bring back")
    is("a settled one says so over its box", el("away").offsetHeight >= 44 && el("away").getBoundingClientRect().bottom <= el("box").getBoundingClientRect().top && back.offsetWidth >= 44 && back.getBoundingClientRect().right <= innerWidth)
    back.click()
    is("and a press brings back the one it went with", JSON.stringify(sent.at(-1)) === JSON.stringify(["settle", {thread:"boss", settled:false}]))
    view.away = {back:"b", is:"Settled", says:"", again:"Start it again"}
    show()
    const both = [press("Start it again"), press("Bring back")]
    is("one with a session of its own has both ways", both.every(it => it && it.offsetWidth >= 44 && it.getBoundingClientRect().right <= innerWidth))
    view.away = {back:null, is:"Set aside", says:"", again:"Start it again"}
    show()
    is("one that was set aside starts again, and nothing brings it back", el("away").textContent === "Set asideStart it again")
    press("Start it again").click()
    is("and a press says so once, from its own page", JSON.stringify(sent.at(-1)) === JSON.stringify(["goes_on", {thread:"b", helper:"b", without:false}]))
    is("it is not done, so it has no check mark", !el("away").querySelector("i"))
    view.away = {back:null, is:"Failed", says:"", again:"Start it again", without:"Carry on without it"}
    show()
    const ways = [press("Start it again"), press("Carry on without it")]
    is("one that failed has both ways, side by side in the line", ways.every(it => it && it.offsetWidth >= 44 && it.getBoundingClientRect().left >= 0 && it.getBoundingClientRect().right <= innerWidth && it.offsetHeight <= 44) && el("away").scrollWidth <= el("away").clientWidth)
    ways[1].click()
    is("and one goes on without it", JSON.stringify(sent.at(-1)) === JSON.stringify(["goes_on", {thread:"b", helper:"b", without:true}]))
    document.body.replaceChildren(document.createElement("pre"))
    document.body.firstChild.id = "said"
    document.body.firstChild.textContent = said.join("\n") + "\n" + (said.some(it => it.startsWith("NO")) ? "FAILED" : "ALL GOOD")
}
