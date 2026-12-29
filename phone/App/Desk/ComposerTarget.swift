/// The address visible when typing began. Only Rust supplies open questions and authorizes answers.
struct ComposerTarget {
    let thread: String?
    let ask: String?
    let prompt: String?
    let placeholder: String?

    @MainActor
    init(_ desk: PhoneDesk) {
        thread = desk.current
        // A restored draft predates this view. Never turn it into an answer without a new edit.
        let question: TalkRow?
        if !desk.text.isEmpty {
            question = nil
        } else if let card = desk.answerCard, card.thread == thread {
            // Keep the tapped address even if a new question appears above it.
            question = card.row
        } else {
            question = desk.rows.first { $0.ask != nil }
        }
        ask = question?.ask
        prompt = question?.text
        placeholder = question?.own
    }

    @MainActor
    func send(on desk: PhoneDesk) {
        guard thread == desk.current else { return }
        desk.send(ask: ask)
    }
}
