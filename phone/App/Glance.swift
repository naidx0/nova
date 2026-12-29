import ActivityKit
import SwiftUI
import WidgetKit

extension View {
    func novaGlance(_ desk: PhoneDesk, previewing: Bool) -> some View {
        modifier(Glance(desk: desk, previewing: previewing))
    }
}

private struct Glance: ViewModifier {
    @Environment(\.scenePhase) private var phase
    let desk: PhoneDesk
    let previewing: Bool
    @AppStorage("liveDetails") private var details = false

    private struct Update: Hashable {
        let state: LiveSession
        let question: String?
    }

    private var update: Update? {
        guard let counts else { return nil }
        let question = desk.needs.first
        let session = question.flatMap { item in desk.threads.first { $0.id == item.thread } }
            ?? desk.threads.first { $0.state == "working" }
        var state = LiveSession(counts: counts)
        if details, let session {
            state.title = String(session.activityTitle.prefix(60))
            let step = question?.row.wants ?? question?.row.text ?? session.activityStep
            state.detail = String(step.prefix(96))
        }
        return Update(state: state, question: details ? question?.id : nil)
    }

    private var counts: SessionCounts? {
        guard desk.paired else { return nil }
        return SessionCounts(working: desk.workingCount, waiting: desk.waitingCount,
                             offline: desk.saved || desk.computers.isEmpty ||
                                desk.computers.contains { $0.reach != "Here" })
    }

    private enum Publication: Equatable {
        case paused
        case ready(Update?)
    }

    func body(content: Content) -> some View {
        // The saved preview is read-only. Wait for the first full projection,
        // including an offline one, before updating widgets or offering actions.
        let ready = phase == .active && !previewing
        let publication = ready ? Publication.ready(update) : .paused
        content.task(id: publication) {
            guard ready, case .ready(let value) = publication else { return }
            let current = value?.state.counts
            // A fresh frame can race the first empty projection at startup.
            if current == nil || current?.busy == false {
                try? await Task.sleep(for: .milliseconds(500))
            }
            while !Task.isCancelled {
                await publish(value)
                guard current?.busy == true, current?.offline == false else { break }
                // Renew only while visible. Suspended apps cannot guarantee live updates.
                try? await Task.sleep(for: .seconds(90))
            }
        }
    }

    private func publish(_ value: Update?) async {
        let current = value?.state.counts
        let previous = CountsSnapshot.read()
        let now = Date()
        if previous?.counts != current || previous.map({ now.timeIntervalSince($0.date) > 900 }) == true {
            do {
                try CountsSnapshot.save(current.map { CountsSnapshot(counts: $0, date: now) })
                WidgetCenter.shared.reloadTimelines(ofKind: SessionCounts.widgetKind)
            } catch {
                // An unavailable app group must not block updates to an existing activity.
            }
        }

        let activities = Activity<NovaActivity>.activities
        guard !Task.isCancelled else { return }
        DecisionIntent.respond = nil
        guard let current, current.busy, var state = value?.state else {
            for activity in activities {
                await activity.end(nil, dismissalPolicy: .immediate)
            }
            return
        }
        if details && !current.offline, let offer = ActivityDecision(desk),
           offer.command == state.detail {
            state.reference = offer.reference
            DecisionIntent.respond = { [weak desk] reference, allow in
                guard reference == offer.reference, let desk,
                      UserDefaults.standard.bool(forKey: "liveDetails"),
                      offer.submit(on: desk, allow: allow) else { return "Not sent. Open Nova." }
                let expected = PermissionReceipt(thread: offer.thread, ask: offer.ask, index: allow ? 0 : 1)
                for _ in 0..<60 {
                    if desk.permissionReceipt == expected { return allow ? "Allowed" : "Denied" }
                    do { try await Task.sleep(for: .milliseconds(100)) } catch { break }
                }
                return "Delivery unconfirmed. Check Nova."
            }
        }
        let content = ActivityContent(state: state, staleDate: now.addingTimeInterval(180))
        if let existing = activities.first {
            await existing.update(content)
        } else if !Task.isCancelled && ActivityAuthorizationInfo().areActivitiesEnabled {
            _ = try? Activity<NovaActivity>.request(attributes: NovaActivity(), content: content, pushType: nil)
        }
    }
}
