/// The address visible when typing began. Only Rust supplies open questions and authorizes answers.
struct ComposerTarget {
    let thread: String?
    let ask: String?
    let prompt: String?
    let placeholder: String?
    let fromCard: Bool

    @MainActor
    init(_ desk: PhoneDesk) {
        // Locking removes the view. The address belongs to the desk's local edit.
        if let editing = desk.composing {
            self = editing
            return
        }
        thread = desk.current
        // A draft restored by Rust has no local address. Never adopt those words.
        let question: TalkRow?
        if !desk.text.isEmpty {
            question = nil
            fromCard = false
        } else if let card = desk.answerCard, card.thread == thread {
            // Keep the tapped address even if a new question appears above it.
            question = card.row
            fromCard = true
        } else {
            question = desk.firstQuestion
            fromCard = false
        }
        ask = question?.ask
        prompt = question?.text
        placeholder = question?.own
    }

    func answers(thread: String?, ask: String) -> Bool {
        self.thread == thread && self.ask == ask
    }

    @MainActor
    func send(on desk: PhoneDesk) {
        guard thread == desk.current else { return }
        desk.send(ask: ask)
    }
}
