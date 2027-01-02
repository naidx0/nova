/** Seconds until the next try, the last of them again and again. */
const WAITS = [2, 4, 8, 15, 30]

/** What a try ended with. Only a cut line is tried again: a refusal says the same the next time. */
export const cut = error => error === "cut" || error instanceof TypeError

/** What happened, in one line. `relay`: whether that was reached, nothing while nobody knows. */
export const happened = (online, relay) =>
    !online ? "You're offline. Nova will reconnect automatically."
    : relay === false ? "Can’t connect right now. Trying again."
    : "Connection lost. Reconnecting."

/** How the line stands. A phone without a net knows nothing new of the computer. `fresh`: this was heard since the phone woke. */
export const stands = (online, fresh, reach) =>
    reach === "Away" ? reach : !online ? "Offline" : !fresh && reach === "Here" ? "Connecting" : reach

/** The word for that. Of a computer that only does not answer nobody knows that it is away. */
export const reachWord = (reach, silent) => reach === "Away" ? silent ? "Not responding" : "Offline" : reach === "Offline" ? "No connection" : reach

/** Nothing goes to the computer now: it is away, or this phone has no net. */
export const isCut = reach => reach === "Away" || reach === "Offline"

/** One try after another, until one succeeds or the person goes another way. */
export class Again {
    #time
    #go
    #next
    #tries = 0
    /** What a try goes on with, the key too. It is let go of at the end. */
    request
    constructor(time = globalThis) { this.#time = time }

    get waiting() { return !!this.#go }

    /** `go` comes after a while. Without a line it comes when that is back. */
    waits(go, online) {
        this.#stops()
        this.#go = go
        if (online) this.#next = this.#time.setTimeout(() => this.now(), WAITS[Math.min(this.#tries++, WAITS.length - 1)] * 1000)
    }

    /** Whether there was one to go on with. */
    now() {
        const go = this.#go
        this.#stops()
        go?.()
        return !!go
    }

    end() {
        this.#stops()
        this.#tries = 0
        this.request = undefined
    }

    #stops() {
        this.#time.clearTimeout(this.#next)
        this.#go = this.#next = undefined
    }
}
