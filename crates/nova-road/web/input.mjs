/** What the round button does with words while an agent works, and the one beside it: in at once, or when it is done. */
export const ways = (works, answer) => works && !answer ? {send:"steer", later:"send"} : {send:"send"}

// At most one message in flight. An old redraw cannot erase what is being typed.
export class Input {
    serial = 0
    text = ""
    // The last words that the page and the desk both had.
    base = ""
    thread = null
    constructor(send) {
        this.send = send
    }
    get answering() {
        return ["choose", "picks"].includes(this.waiting?.action)
    }
    get typing() {
        return this.answering || this.waiting?.action === "edit" || this.waiting?.action === "recover"
    }
    get locked() {
        return !!this.next || (!!this.waiting && !this.typing)
    }
    get saved() {
        return !this.waiting
    }
    sendOne(message) {
        this.waiting = {...message, serial: ++this.serial}
        this.send(this.waiting)
    }
    sendText() {
        this.sendOne({action:"edit", thread:this.thread, text:this.text, was:this.base})
    }
    edit(text) {
        if (this.locked || !this.thread) return
        this.text = text
        if (!this.waiting) this.sendText()
    }
    press(action, extra = {}) {
        if (this.locked || (this.answering && ["choose", "picks"].includes(action))) return false
        const here = ["send", "steer", "stop", "choose", "picks", "aside", "older"].includes(action)
        const message = here ? {action, thread:this.thread, ...extra} : {action, ...extra}
        // What goes out is what stood there when it was pressed.
        if (action === "send" || action === "steer") message.text = this.text
        if (this.waiting) this.next = message
        else this.sendOne(message)
        return true
    }
    show(view, ack, keep) {
        if (ack < this.serial) return this.text
        if (ack !== this.serial) throw Error()
        let lost
        if (this.typing && view.current !== this.thread) {
            // The worker can acknowledge a declined action. Only the old box keeps its last words.
            if (this.next?.thread === this.thread) this.next = undefined
            if (this.text.trim()) lost = {thread:this.thread, text:this.text}
        } else if (this.typing) {
            if (this.waiting.action === "edit") this.base = this.waiting.text
            if (this.text !== this.base) {
                this.sendText()
                return this.text
            }
            // A choice can wait behind edits already visible at the press. Refresh only the local
            // part of the revision, and only if those exact words and the same offer remain.
            const next = this.next
            if (next?.action === "draft") {
                const offer = view.also
                if (view.draft === this.text && offer?.draft === next.draft &&
                    offer.rev.split(":")[0] === next.rev.split(":")[0]) next.rev = offer.rev
                else this.next = undefined
            }
            // Nobody typed here since. Perhaps somebody did on another device.
        }
        this.waiting = undefined
        this.thread = view.current
        this.text = this.base = view.draft
        if (lost) keep?.(lost)
        if (this.next && !this.waiting) {
            const next = this.next
            this.next = undefined
            this.sendOne(next)
        }
        return this.text
    }
}

// A routine belongs to this computer, even when no thread is open.
export class Sentence {
    constructor(send) {
        this.send = send
    }
    get saved() {
        return this.pending === undefined
    }
    edit(text) {
        this.text = text
        if (this.saved) {
            this.pending = text
            this.send(text)
        }
    }
    confirm() {
        if (this.saved) throw Error()
        const done = this.pending
        this.pending = undefined
        if (this.text !== done) this.edit(this.text)
    }
}

// A static site can carry the same fragment as the native link.
export function invitation(hash) {
    return /^#[a-f0-9]{64}\.[a-f0-9]{32}$/i.test(hash) ? "nova://join/" + hash : ""
}

/** Own words to a question, kept until they are there. Of more than eight the oldest go. */
export const replies = {
    all:{},
    write(to, text) {
        const {[to]:was, ...rest} = replies.all, all = [...Object.entries(rest), ...text ? [[to, text]] : []].slice(-8)
        replies.all = Object.fromEntries(all)
        if (was || text) replies.keep(all.length ? JSON.stringify(replies.all) : "")
    },
    sent(text) { replies.write(Object.keys(replies.all).find(to => replies.all[to] === text), "") }
}
