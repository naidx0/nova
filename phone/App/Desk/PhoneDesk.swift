import Foundation
import Observation
#if NOVA_WALK && targetEnvironment(simulator)
import QuartzCore
#endif

@MainActor @Observable final class PhoneDesk {
    enum Page: Hashable {
        case talk
    }

    private(set) var paired = false
    private(set) var permissionReceipt: PermissionReceipt?
    private(set) var pairing = false
    var note: String?
    var unsaved: String?
    enum Destination: Hashable { case chats, inbox, usage, settings }
    var section: Destination = .chats
    var path: [Page] = [] {
        didSet {
            #if NOVA_WALK && targetEnvironment(simulator)
            if oldValue.isEmpty != path.isEmpty {
                FrameProbe.begin(path.isEmpty ? .leaveChat : .enterChat)
            }
            #endif
        }
    }
    private(set) var current: String?
    private(set) var nova: String?
    private(set) var limits: [PlanLimit] = []
    private(set) var needs: [HomeQuestion] = []
    private(set) var answerCard: HomeQuestion?
    private(set) var inbox: InboxState?
    private(set) var places: WorkPlaces?
    private(set) var choosing: ModelChoices?
    private(set) var asksWho = false
    private(set) var threads: [Session] = []
    private(set) var computers: [Computer] = []
    private(set) var saved = false
    private(set) var reach = "Connecting"
    private(set) var owner = false
    private(set) var model: [String]?
    private(set) var running = false
    private(set) var older = false
    @ObservationIgnored private var growing: (id: String, stream: ParagraphStream)?
    @ObservationIgnored private(set) var transcriptRevision: UInt64 = 0
    private(set) var rows: [TalkRow] = []
    private(set) var firstQuestion: TalkRow?
    let pictures = PictureRequests()
    var preparation = AttachmentPreparation<AttachmentSource>()
    private var destinationRevision: UInt64 = 0
    var transferring: Bool { preparation.busy || !uploading.isEmpty }
    var modelLocked: Bool { locked || transferring }
    var destinationLocked: Bool { modelLocked || !attachments.isEmpty }
    var attachmentDestination: AttachmentDestination? {
        guard let current, ComposerTarget(self).ask == nil else { return nil }
        return AttachmentDestination(thread: current, revision: destinationRevision)
    }
    private(set) var attachments: [String] = []
    private(set) var uploading: [String] = []
    private(set) var text = ""
    private(set) var composing: ComposerTarget?
    private(set) var sentFeedback: UInt64 = 0
    private(set) var doneFeedback: UInt64 = 0
    var session: Session? { threads.first { $0.id == current } }
    var reading: Bool { path.last == .talk }
    var workingCount: Int { threads.count { $0.state == "working" } }
    var waitingCount: Int { threads.count { $0.state == "asks" } }

    @ObservationIgnored private let sendCommand: (String) -> UInt64?
    @ObservationIgnored private var draft = ""
    @ObservationIgnored private var ack: UInt64 = 0
    @ObservationIgnored private var dirty = false
    private var waiting: (serial: UInt64, command: DeskCommand)?
    private var next: DeskCommand?
    var locked: Bool { next != nil || (waiting != nil && waiting?.command.action != .edit) }

    init(send: @escaping (String) -> UInt64?) {
        sendCommand = send
    }

    func apply(_ envelope: Data) throws {
        try apply(JSONDecoder().decode(DeskFrame.self, from: envelope))
    }

    func apply(_ frame: DeskFrame) throws {
        guard frame.ack >= ack else { return }
        let change = frame.view
        #if NOVA_WALK && targetEnvironment(simulator)
        let started = CACurrentMediaTime()
        defer {
            let finished = change.rows?.fresh.contains { $0.md == true && $0.live == false } == true
            FrameProbe.record(finished ? .finishAnswer : .deskUpdate, since: started)
        }
        #endif
        if let splice = change.rows {
            let range = try splice.range(in: frame.full == true ? 0 : rows.count)
            transcriptRevision &+= 1
            if frame.full == true { growing = nil }
            var fresh = splice.fresh
            for i in fresh.indices {
                let id = fresh[i].id
                if fresh[i].live == true, let text = fresh[i].text {
                    let markdown = fresh[i].md == true
                    if growing?.id != id || growing?.stream.markdown != markdown {
                        growing = (id, ParagraphStream(markdown: markdown))
                    }
                    growing?.stream.accept(text)
                    fresh[i].paragraphs = growing?.stream.blocks
                } else if growing?.id == id {
                    growing = nil
                }
            }
            // Isolate the composer's question from updates to the streaming answer.
            let questionsChanged = frame.full == true || fresh.contains { $0.ask != nil }
                || (firstQuestion != nil && rows[range].contains { $0.ask != nil })
            if frame.full == true {
                rows = fresh
            } else {
                if reading, case .same = change.current,
                   splice.fresh.contains(where: { row in
                       row.md == true && row.live == false && rows[range].contains { $0.id == row.id && $0.live == true }
                   }) {
                    doneFeedback &+= 1
                }
                rows.replaceSubrange(range, with: fresh)
            }
            if questionsChanged {
                let nextQuestion = rows.first { $0.ask != nil }
                if firstQuestion != nextQuestion { firstQuestion = nextQuestion }
            }
            #if NOVA_WALK && targetEnvironment(simulator)
            FrameProbe.receive(fresh)
            #endif
        }
        ack = frame.ack
        if paired != frame.paired { paired = frame.paired }
        if pairing != frame.pairing { pairing = frame.pairing }
        if let value = frame.note { note = value }
        if let value = change.limits { limits = value }
        if case .set(let value) = change.permissionReceipt { permissionReceipt = value }
        if let value = change.needs { needs = value }
        if case .set(let value) = change.inbox { inbox = value }
        if case .set(let value) = change.places {
            if places?.computer != value?.computer || places?.project != value?.project { destinationChanged() }
            places = value
        }
        if case .set(let value) = change.choosing { choosing = value }
        if let value = change.asksWho { asksWho = value }
        if let value = change.threads { threads = value }
        if let value = change.computers { computers = value }
        if let value = change.saved { saved = value }
        if let value = change.reach { reach = value }
        if let value = change.owner { owner = value }
        if let value = change.running { running = value }
        if let value = change.older { older = value }
        if let value = change.draft { draft = value }
        if case .set(let value) = change.model, value != model {
            destinationChanged()
            model = value
        }
        if case .set(let value) = change.nova { nova = value }
        if case .set(let value) = change.current, value != current {
            if (dirty || waiting?.command.action == .edit), !text.isEmpty { unsaved = text }
            dirty = false
            next = nil
            pictures.reset()
            destinationChanged()
            current = value
            composing = nil
            if answerCard?.thread != current { answerCard = nil }
            text = draft
            if value == nil { path.removeAll { $0 == .talk } }
        }
        if let value = change.attachments { attachments = value }
        if let value = change.uploading { uploading = value }
        if let reply = frame.copy, reply.thread == current { pictures.deliver(reply) }
        receive()
        // A pending open validates its card in showTalk. Once open, retire a closed
        // card immediately. Any words already being typed retain their own address.
        if let cards = change.needs, let card = answerCard, card.thread == current, waiting?.command.action != .open {
            answerCard = cards.first { $0.thread == card.thread && $0.row.ask == card.row.ask }
        }
        if frame.goes == true, current != nil { showTalk() }
    }

    func open(_ thread: String, answering ask: String? = nil) {
        guard !locked else { return }
        let card = ask.flatMap { question(thread, $0) }
        guard ask == nil || card != nil else { return }
        if current == thread {
            answerCard = card
            showTalk()
        } else if press(.init(action: .open, thread: thread)) {
            answerCard = card
        }
    }

    func showInbox() { path = []; section = .inbox }
    func showChats() { path = []; section = .chats }

    func prepare(_ source: AttachmentSource, at destination: AttachmentDestination?) {
        guard !locked, let destination, destination == attachmentDestination else { return }
        preparation.begin(source, for: destination.thread, current: current)
    }

    // Selections can share a display name. Invalidate an old picker even if
    // a subsequent selection returns to the same computer, project or model.
    private func destinationChanged() {
        destinationRevision &+= 1
        preparation.cancel()
        if next?.action == .file || next?.action == .photo { next = nil }
    }

    private func question(_ thread: String, _ ask: String) -> HomeQuestion? {
        let card = needs.first { $0.thread == thread && $0.row.ask == ask }
        if card == nil { note = "This question changed. Check it again." }
        return card
    }

    private func showTalk() {
        // The desk can close a question between a tap and the open acknowledgement.
        if let card = answerCard, let ask = card.row.ask {
            answerCard = question(card.thread, ask)
            guard answerCard != nil else { return }
        }
        if !reading { path.append(.talk) }
    }

    func edit(_ value: String, at address: ComposerTarget? = nil) {
        guard !locked, current != nil, text != value else { return }
        if value.isEmpty {
            composing = nil
        } else if text.isEmpty {
            let target = address ?? ComposerTarget(self)
            guard target.thread == current else { return }
            composing = target
        }
        text = value
        dirty = true
        flush()
    }

    func send(steer: Bool = false, ask: String? = nil) {
        guard let current, (ask == nil && !attachments.isEmpty) || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        guard ask == composing?.ask else { return }
        if let ask, composing?.fromCard == true {
            guard question(current, ask) != nil else { return }
        }
        press(.init(action: steer ? .steer : .send, thread: current, text: text, ask: ask))
    }

    // Check both the press and dispatch. An edit can delay a command until
    // after the desk has received a new question or attachment.
    private func acceptsAttachments(for command: DeskCommand) -> Bool {
        switch command.action {
        case .project, .computer: return !destinationLocked
        case .model, .effort, .models, .olderModels: return !modelLocked
        case .photo, .file:
            guard let destination = attachmentDestination else { return false }
            return command.thread == destination.thread
        case .send, .steer:
            return !transferring && (command.ask == nil || attachments.isEmpty)
        default: return true
        }
    }

    @discardableResult
    func press(_ command: DeskCommand) -> Bool {
        // Focus has no draft to reconcile. Its serial can pass a pending edit or send.
        if command.action == .active || command.action == .small || command.action == .look { return issue(command) }
        guard !locked, acceptsAttachments(for: command) else { return false }
        if waiting != nil || dirty {
            next = command
            flush()
            return next != nil || waiting != nil
        }
        return issue(command)
    }

    @discardableResult
    private func issue(_ command: DeskCommand) -> Bool {
        guard acceptsAttachments(for: command) else { return false }
        guard let data = try? JSONEncoder().encode(command),
              let serial = sendCommand(String(decoding: data, as: UTF8.self)) else {
            note = "Nova is busy. Try again."
            return false
        }
        switch command.action {
        case .project, .computer, .model, .effort: destinationChanged()
        default: break
        }
        if command.action != .active && command.action != .small && command.action != .look { waiting = (serial, command) }
        return true
    }

    // One edit can be crossing the bridge. Coalesce later typing, then dispatch the exact press it preceded.
    private func flush() {
        guard waiting == nil else { return }
        if dirty, let current {
            if issue(.init(action: .edit, thread: current, text: text, was: draft)) {
                dirty = false
            } else {
                next = nil
            }
        } else if let command = next {
            next = nil
            issue(command)
        }
    }

    private func receive() {
        if let pending = waiting {
            guard ack >= pending.serial else { return }
            waiting = nil
            let command = pending.command
            if reading, command.thread == current, draft.isEmpty, attachments.isEmpty,
               command.action == .send || command.action == .steer {
                sentFeedback &+= 1
            }
            switch command.action {
            case .open where current == command.thread, .new where current != nil:
                showTalk()
            case .open:
                answerCard = nil
            case .send where command.thread == current && command.ask == answerCard?.row.ask && draft.isEmpty:
                answerCard = nil
            case .edit where command.thread == current && command.text != draft:
                if !dirty, !text.isEmpty { unsaved = text }
                next = nil
            default:
                break
            }
        }
        if !dirty, text != draft {
            composing = nil
            text = draft
        }
        flush()
    }
}
